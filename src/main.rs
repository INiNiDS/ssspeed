use axum::body::Body;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Query, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json, Router};
use bytes::Bytes;
use clerk_rs::validators::authorizer::ClerkJwt;
use clerk_rs::validators::axum::ClerkLayer;
use clerk_rs::validators::jwks::MemoryCacheJwksProvider;
use clerk_rs::{Clerk, ClerkConfiguration};
use futures_util::StreamExt;
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Pool, Sqlite};
use std::collections::HashMap;
use std::env;
use std::str::FromStr;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tower_http::cors::{Any, CorsLayer};

const DAILY_LIMITS: i64 = 10;
const SESSION_TTL: Duration = Duration::from_secs(120);

/// City / operator / ASN resolved from the client IP (like Ookla shows).
#[derive(Clone)]
struct GeoInfo {
    operator: String,
    city: String,
    asn: Option<String>,
    is_mobile: i64,
}
impl GeoInfo {
    fn unknown() -> Self {
        Self {
            operator: "unknown".to_string(),
            city: "unknown".to_string(),
            asn: None,
            is_mobile: 0,
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    pool: Pool<Sqlite>,
    pub buf: Bytes,
    sessions: Arc<Mutex<HashMap<String, Instant>>>,
    geo_cache: Arc<Mutex<HashMap<String, GeoInfo>>>,
}
#[derive(Serialize, Deserialize, Debug)]
pub struct DownloadQuery {
    pub bytes: Option<usize>,
}

#[tokio::main]
async fn main() -> color_eyre::Result<()> {
    dotenvy::dotenv()?;

    let conf = ClerkConfiguration::new(env::var("CLERK_SECRET_KEY")?);
    let clerk = Clerk::new(conf);
    let jwks = MemoryCacheJwksProvider::new(clerk);

    let options = SqliteConnectOptions::from_str(&env::var("DATABASE_URL")?)?
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(Duration::from_secs(5))
        .foreign_keys(true);

    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(options)
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;

    let mut raw = vec![0u8; 10_000_000];
    rand::rng().fill_bytes(&mut raw);

    let state = AppState {
        pool,
        buf: Bytes::from(raw),
        sessions: Arc::new(Mutex::new(Default::default())),
        geo_cache: Arc::new(Mutex::new(Default::default())),
    };
    let router = Router::new()
        .route("/download", axum::routing::get(download))
        .route("/upload", axum::routing::post(upload))
        .route("/start", axum::routing::post(start))
        .route("/result", axum::routing::post(record_result))
        .layer(DefaultBodyLimit::disable())
        .layer(ClerkLayer::new(jwks, None, true))
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
                .allow_headers(Any),
        )
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:7645").await?;
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;

    Ok(())
}

async fn download(
    State(state): State<AppState>,
    Query(q): Query<DownloadQuery>,
    Extension(jwt): Extension<ClerkJwt>,
) -> Response {
    let user_key = jwt.sub;
    if !has_session(&state, &user_key) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let size = q.bytes.unwrap_or(0).min(50_000_000);
    let mut header = HeaderMap::new();
    header.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    header.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    header.insert("timing-allow-origin", HeaderValue::from_static("*"));

    if size == 0 {
        return (StatusCode::OK, header, ()).into_response();
    }

    let chunk = state.buf.slice(..size);
    (StatusCode::OK, header, chunk).into_response()
}

async fn upload(
    State(state): State<AppState>,
    Extension(jwt): Extension<ClerkJwt>,
    body: Body,
) -> Response {
    let user_key = jwt.sub;
    if !has_session(&state, &user_key) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut stream = body.into_data_stream();
    let mut total = 0;

    let mut header = HeaderMap::new();
    header.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    header.insert("timing-allow-origin", HeaderValue::from_static("*"));

    while let Some(chunk) = stream.next().await {
        // Modern rust is majestic
        let Ok(bytes) = chunk else {
            return StatusCode::BAD_REQUEST.into_response();
        };

        total += bytes.len();
        if total > 50_000_000 {
            return StatusCode::PAYLOAD_TOO_LARGE.into_response();
        }
    }
    (StatusCode::OK, header, ()).into_response()
}

fn day_utc() -> i64 {
    (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        / 86_400) as i64
}

fn geo_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(2))
            .user_agent("ssspeed/0.1")
            .build()
            .expect("geo http client")
    })
}

/// Real client IP: behind a proxy/tunnel the socket address is the proxy,
/// so prefer CF-Connecting-IP / X-Forwarded-For / X-Real-IP when present.
fn client_ip(headers: &HeaderMap, addr: &SocketAddr) -> Option<IpAddr> {
    for name in ["cf-connecting-ip", "x-real-ip", "x-forwarded-for"] {
        if let Some(v) = headers.get(name).and_then(|v| v.to_str().ok()) {
            if let Some(first) = v.split(',').next() {
                if let Ok(ip) = first.trim().parse::<IpAddr>() {
                    return Some(ip);
                }
            }
        }
    }
    Some(addr.ip())
}

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            !(v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_unspecified()
                || v4.is_documentation())
        }
        IpAddr::V6(v6) => !(v6.is_loopback() || v6.is_unspecified() || v6.is_unique_local()),
    }
}

/// City / operator / ASN / mobile flag for a public IP via ip-api.com.
/// Any failure yields "unknown" — geolocation must never fail a result.
async fn lookup_geo(ip: IpAddr) -> GeoInfo {
    if !is_public_ip(ip) {
        return GeoInfo::unknown();
    }
    let url = format!(
        "http://ip-api.com/json/{ip}?fields=status,city,isp,org,as,mobile"
    );
    let resp = geo_client().get(url).send().await;
    let Ok(resp) = resp else {
        return GeoInfo::unknown();
    };
    let Ok(v) = resp.json::<serde_json::Value>().await else {
        return GeoInfo::unknown();
    };
    if v.get("status").and_then(|s| s.as_str()) != Some("success") {
        return GeoInfo::unknown();
    }
    let text = |k: &str| {
        v.get(k)
            .and_then(|x| x.as_str())
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty())
    };
    GeoInfo {
        operator: text("isp").or_else(|| text("org")).unwrap_or_else(|| "unknown".into()),
        city: text("city").unwrap_or_else(|| "unknown".into()),
        asn: text("as"),
        is_mobile: if v.get("mobile").and_then(|m| m.as_bool()) == Some(true) { 1 } else { 0 },
    }
}

async fn geo_for(state: &AppState, ip: IpAddr) -> GeoInfo {
    let key = ip.to_string();
    if let Some(g) = state.geo_cache.lock().unwrap().get(&key) {
        return g.clone();
    }
    let geo = lookup_geo(ip).await;
    state.geo_cache.lock().unwrap().insert(key, geo.clone());
    geo
}

fn has_session(state: &AppState, user: &str) -> bool {
    state
        .sessions
        .lock()
        .unwrap()
        .get(user)
        .is_some_and(|exp| *exp > Instant::now())
}

#[derive(Serialize, Deserialize, Debug)]
pub struct ResultBody {
    pub download_mbps: Option<f64>,
    pub upload_mbps: Option<f64>,
    pub ping_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
}

#[derive(sqlx::FromRow)]
struct BestRow {
    best_download_mbps: f64,
    best_upload_mbps: f64,
    best_ping_ms: f64,
    best_jitter_ms: f64,
}

/// Records a finished speed test against the caller's personal bests
/// (best_results, scope = Clerk user id) and reports which metrics just
/// became new records. The first run only sets the baseline (all flags false).
async fn record_result(
    State(state): State<AppState>,
    Extension(jwt): Extension<ClerkJwt>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(body): Json<ResultBody>,
) -> Response {
    let valid = [body.download_mbps, body.upload_mbps, body.ping_ms, body.jitter_ms]
        .into_iter()
        .all(|v| v.is_none_or(|x| x.is_finite() && x >= 0.0));
    if !valid
        || [body.download_mbps, body.upload_mbps, body.ping_ms, body.jitter_ms]
            .iter()
            .all(|v| v.is_none())
    {
        return StatusCode::BAD_REQUEST.into_response();
    }

    // Where the test came from: city / operator / ASN by client IP.
    let geo = match client_ip(&headers, &addr) {
        Some(ip) => geo_for(&state, ip).await,
        None => GeoInfo::unknown(),
    };

    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            eprintln!("bests db error: {e}");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    let prev = sqlx::query_as::<_, BestRow>(
        "SELECT best_download_mbps, best_upload_mbps, best_ping_ms, best_jitter_ms \
         FROM best_results WHERE scope = ?1",
    )
    .bind(&jwt.sub)
    .fetch_optional(&mut *tx)
    .await;
    let prev = match prev {
        Ok(p) => p,
        Err(e) => {
            eprintln!("bests db error: {e}");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };

    // Missing metrics keep the stored value; on a first run they start from
    // the worst possible sentinel (0 for speeds, huge for ping/jitter).
    let worse_dl = 0.0;
    let worse_ping = 1e9;
    let (prev_dl, prev_ul, prev_ping, prev_jitter) = match &prev {
        Some(p) => (p.best_download_mbps, p.best_upload_mbps, p.best_ping_ms, p.best_jitter_ms),
        None => (worse_dl, worse_dl, worse_ping, worse_ping),
    };
    let flags = (
        prev.is_some() && body.download_mbps.is_some_and(|v| v > prev_dl),
        prev.is_some() && body.upload_mbps.is_some_and(|v| v > prev_ul),
        prev.is_some() && body.ping_ms.is_some_and(|v| v < prev_ping),
        prev.is_some() && body.jitter_ms.is_some_and(|v| v < prev_jitter),
    );
    let next_dl = body.download_mbps.map_or(prev_dl, |v| v.max(prev_dl));
    let next_ul = body.upload_mbps.map_or(prev_ul, |v| v.max(prev_ul));
    let next_ping = body.ping_ms.map_or(prev_ping, |v| v.min(prev_ping));
    let next_jitter = body.jitter_ms.map_or(prev_jitter, |v| v.min(prev_jitter));

    let saved = sqlx::query(
        "INSERT INTO best_results (scope, best_download_mbps, best_upload_mbps, best_ping_ms, best_jitter_ms) \
         VALUES (?1, ?2, ?3, ?4, ?5) \
         ON CONFLICT (scope) DO UPDATE SET \
             best_download_mbps = excluded.best_download_mbps, \
             best_upload_mbps = excluded.best_upload_mbps, \
             best_ping_ms = excluded.best_ping_ms, \
             best_jitter_ms = excluded.best_jitter_ms, \
             updated_at = unixepoch()",
    )
    .bind(&jwt.sub)
    .bind(next_dl)
    .bind(next_ul)
    .bind(next_ping)
    .bind(next_jitter)
    .execute(&mut *tx)
    .await;
    if let Err(e) = saved {
        eprintln!("bests db error: {e}");
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }

    // Log the measurement itself, with the just-computed best flags and the
    // geo resolution, in the same transaction. score is still a placeholder
    // (0/10) until scoring exists; rows are only written when all four
    // metrics are present (the measurements columns are NOT NULL).
    if let (Some(dl), Some(ul), Some(p), Some(j)) =
        (body.download_mbps, body.upload_mbps, body.ping_ms, body.jitter_ms)
    {
        let all_flags = flags.0 && flags.1 && flags.2 && flags.3;
        let logged = sqlx::query(
            "INSERT INTO measurements \
             (user_key, operator, city, asn, is_mobile, download_mbps, upload_mbps, ping_ms, jitter_ms, score, max_score, \
              is_best_download, is_best_upload, is_best_ping, is_best_jitter, is_all_best) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, 10.0, ?10, ?11, ?12, ?13, ?14)",
        )
        .bind(&jwt.sub)
        .bind(&geo.operator)
        .bind(&geo.city)
        .bind(&geo.asn)
        .bind(geo.is_mobile)
        .bind(dl)
        .bind(ul)
        .bind(p)
        .bind(j)
        .bind(flags.0 as i64)
        .bind(flags.1 as i64)
        .bind(flags.2 as i64)
        .bind(flags.3 as i64)
        .bind(all_flags as i64)
        .execute(&mut *tx)
        .await;
        if let Err(e) = logged {
            eprintln!("measurements db error: {e}");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    }

    if let Err(e) = tx.commit().await {
        eprintln!("bests db error: {e}");
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }

    let all_best = flags.0 && flags.1 && flags.2 && flags.3;
    Json(json!({
        "flags": {
            "download": flags.0,
            "upload": flags.1,
            "ping": flags.2,
            "jitter": flags.3,
        },
        "all_best": all_best,
        "best": {
            "download_mbps": next_dl,
            "upload_mbps": next_ul,
            "ping_ms": next_ping,
            "jitter_ms": next_jitter,
        },
    }))
    .into_response()
}

async fn start(State(state): State<AppState>, Extension(jwt): Extension<ClerkJwt>) -> Response {
    let res = sqlx::query_scalar::<_, i64>(
        "INSERT INTO user_daily_limits (user_key, day_utc, speedtests_used)
         VALUES (?1, ?2, 1)
         ON CONFLICT (user_key, day_utc)
         DO UPDATE SET speedtests_used = speedtests_used + 1
         WHERE speedtests_used < ?3
         RETURNING speedtests_used",
    )
    .bind(&jwt.sub)
    .bind(day_utc())
    .bind(DAILY_LIMITS)
    .fetch_optional(&state.pool)
    .await;

    match res {
        Ok(Some(used)) => {
            let mut s = state.sessions.lock().unwrap();
            let now = Instant::now();
            s.retain(|_, exp| *exp > now);
            s.insert(jwt.sub, now + SESSION_TTL);
            Json(json!({ "used": used, "left": DAILY_LIMITS - used })).into_response()
        }
        Ok(None) => StatusCode::TOO_MANY_REQUESTS.into_response(),
        Err(e) => {
            eprintln!("limits db error: {e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}
