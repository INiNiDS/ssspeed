use std::env;
use std::str::FromStr;
use std::time::Duration;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::{header, HeaderMap, Method, StatusCode, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::Router;
use bytes::Bytes;
use futures_util::StreamExt;
use rand::Rng;
use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Pool, Sqlite};
use tower_http::cors::{Any, CorsLayer};

#[derive(Clone)]
pub struct AppState {
    pool: Pool<Sqlite>,
    pub buf: Bytes
}
#[derive(Serialize, Deserialize, Debug)]
pub struct DownloadQuery {
    pub bytes: Option<usize>
}

#[tokio::main]
async fn main() -> color_eyre::Result<()> {
    dotenvy::dotenv()?;

    let options = SqliteConnectOptions::from_str(&env::var("DATABASE_URL")?)?
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(Duration::from_secs(5))
        .foreign_keys(true);

    let pool = SqlitePoolOptions::new().max_connections(5).connect_with(options).await?;
    sqlx::migrate!("./migrations").run(&pool).await?;

    let mut raw = vec![0u8; 10_000_000];
    rand::rng().fill_bytes(&mut raw);

    let state = AppState {pool, buf: Bytes::from(raw) };
    let router = Router::new()
        .route("/download/", axum::routing::get(download))
        .route("/upload/", axum::routing::post(upload))
        .layer(DefaultBodyLimit::disable())
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
                .allow_headers(Any)
        )
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:7645").await?;
    axum::serve(listener,router).await?;

    Ok(())
}


async fn download(
    State(state): State<AppState>,
    Query(q): Query<DownloadQuery>
) -> Response {
    let size = q.bytes.unwrap_or(0).min(50_000_000);
    let mut header = HeaderMap::new();
    header.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    header.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    header.insert("timing-allow-origin", HeaderValue::from_static("*"));

    if size == 0 {
        return (StatusCode::OK, header, ()).into_response();
    }

    let chunk = state.buf.slice(..size);
    (StatusCode::OK, header, chunk).into_response()
}

async fn upload(body: Body) -> Response {
    let mut stream = body.into_data_stream();
    let mut total = 0;

    let mut header = HeaderMap::new();
    header.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    header.insert("timing-allow-origin", HeaderValue::from_static("*"));

    while let Some(chunk) = stream.next().await { // Modern rust is majestic
        let Ok(bytes) = chunk else {
            return StatusCode::BAD_REQUEST.into_response()
        };

        total += bytes.len();
        if total > 50_000_000 {
            return StatusCode::PAYLOAD_TOO_LARGE.into_response()
        }
    }
    (StatusCode::OK, header, ()).into_response()
}