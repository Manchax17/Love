mod config;

use config::Config;
use sqlx::postgres::PgPoolOptions;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> Result<(), String> {
    tracing_subscriber::fmt().json().init();
    let config = Config::from_env()?;
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(&config.database_url)
        .await
        .map_err(|_| "could not connect to PostgreSQL")?;
    sqlx::migrate!()
        .run(&pool)
        .await
        .map_err(|_| "could not apply PostgreSQL migrations")?;
    let state = dateapp_api::AppState::from_env(pool, config.location_ttl_seconds)?;
    let listener = TcpListener::bind(config.bind_addr)
        .await
        .map_err(|_| "could not bind the configured HTTP address")?;
    tracing::info!(bind = %config.bind_addr, "HTTP listener ready");
    tokio::spawn(state.clone().maintain());
    axum::serve(listener, dateapp_api::app(state))
        .with_graceful_shutdown(async {
            if tokio::signal::ctrl_c().await.is_err() {
                tracing::error!("could not install shutdown signal handler");
                std::future::pending::<()>().await;
            }
        })
        .await
        .map_err(|_| "HTTP server stopped unexpectedly".into())
}
