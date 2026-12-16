// nexxo-fp: 12c0ad66
use std::{sync::Arc, time::Duration};

use sqlx::postgres::PgPoolOptions;
use tower_http::trace::TraceLayer;

mod auth;
mod config;
mod error;
mod ledger;
mod routes;
mod state;
mod web;

/// Any migration run must hold this lock, so two starting containers cannot
/// race each other through the same schema change.
const MIGRATION_LOCK: i64 = 0x0074_6c77;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "server=info,tower_http=info".into()),
        )
        .init();

    let cfg = Arc::new(config::Config::from_env()?);
    if cfg.otp_echo {
        tracing::warn!(
            "OTP_ECHO is on: sign-in codes appear in the log and in API responses. Development only."
        );
    }

    let db = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(10))
        .connect(&cfg.database_url)
        .await?;

    {
        let mut conn = db.acquire().await?;
        sqlx::query("SELECT pg_advisory_lock($1)")
            .bind(MIGRATION_LOCK)
            .execute(&mut *conn)
            .await?;
        let migrated = sqlx::migrate!("./migrations").run(&mut *conn).await;
        let _ = sqlx::query("SELECT pg_advisory_unlock($1)")
            .bind(MIGRATION_LOCK)
            .execute(&mut *conn)
            .await;
        migrated?;
    }
    tracing::info!("schema is up to date");

    let state = state::AppState {
        db,
        cfg: cfg.clone(),
        http: reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()?,
        webauthn: Arc::new(auth::passkey::build(&cfg)?),
        limits: state::RateLimiter::default(),
        challenges: state::ChallengeStore::default(),
    };

    let app = routes::router(state).layer(TraceLayer::new_for_http());
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", cfg.port)).await?;
    tracing::info!(port = cfg.port, rp_id = %cfg.rp_id, "listening");
    axum::serve(listener, app).await?;
    Ok(())
}
