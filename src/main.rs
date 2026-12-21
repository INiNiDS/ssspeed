use std::env;
use std::str::FromStr;
use std::time::Duration;
use axum::http::{Method, StatusCode};
use axum::Router;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Pool, Sqlite};
use tower_http::cors::{Any, CorsLayer};

struct AppState {
    pool: Pool<Sqlite>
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

    let state = AppState {pool};
    let router = Router::new()
        .route("/something", axum::routing::get(something))
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
                .allow_headers(Any)
        );

    let listener = tokio::net::TcpListener::bind("0.0.0.0:7645").await?;
    axum::serve(listener,router).await?;

    Ok(())
}

async fn something() -> Result<String, StatusCode> {
    Ok("Something".to_string())
}