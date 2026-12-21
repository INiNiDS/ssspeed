use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Query, State};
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
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tower_http::cors::{Any, CorsLayer};

const DAILY_LIMITS: i64 = 10;
const SESSION_TTL: Duration = Duration::from_secs(120);

#[derive(Clone)]
pub struct AppState {
    pool: Pool<Sqlite>,
    pub buf: Bytes,
    sessions: Arc<Mutex<HashMap<String, Instant>>>,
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
    };
    let router = Router::new()
        .route("/download", axum::routing::get(download))
        .route("/upload", axum::routing::post(upload))
        .route("/start", axum::routing::post(start))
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
    axum::serve(listener, router).await?;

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

fn has_session(state: &AppState, user: &str) -> bool {
    state
        .sessions
        .lock()
        .unwrap()
        .get(user)
        .is_some_and(|exp| *exp > Instant::now())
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
