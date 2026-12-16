// nexxo-fp: 3eba016d
use axum::{
    Json, Router,
    extract::State,
    middleware::from_fn,
    routing::{get, post},
};
use serde_json::{Value, json};
use tower_http::compression::CompressionLayer;

use crate::{
    auth::{MaybeUser, user_json, wallet_account},
    error::AppResult,
    ledger,
    state::AppState,
    web,
};

pub mod auth;
pub mod events;
pub mod ledger_view;
pub mod links;
pub mod money;
pub mod stripe;

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(health))
        .route("/api/me", get(me))
        .nest("/api/auth", auth::router())
        .route("/api/ledger", get(money::list))
        .route("/api/events", get(events::stream))
        .route("/api/ledger/all", get(ledger_view::all))
        .route("/api/transfers", post(money::transfer))
        .route("/api/dev/credit", post(money::dev_credit))
        .route("/api/topups", post(stripe::create_topup))
        .route("/api/topups/sync", post(stripe::sync_topup))
        .route("/api/links", post(links::create).get(links::list))
        .route("/api/links/{slug}/cancel", post(links::cancel))
        .route("/api/public/links/{slug}", get(links::public_view))
        .route("/api/public/links/{slug}/pay/card", post(links::pay_card))
        .route(
            "/api/public/links/{slug}/pay/card/sync",
            post(links::sync_card),
        )
        .route(
            "/api/public/links/{slug}/pay/wallet",
            post(links::pay_wallet),
        )
        .route("/api/webhooks/stripe", post(stripe::webhook))
        // Everything else is the embedded SPA; the default predicate already
        // leaves the event stream uncompressed.
        .fallback(web::serve)
        .layer(CompressionLayer::new())
        .layer(from_fn(web::security_headers))
        .with_state(state)
}

/// Public origin without a trailing slash, for links and redirects.
pub fn origin(state: &AppState) -> String {
    state
        .cfg
        .public_origin
        .as_str()
        .trim_end_matches('/')
        .to_string()
}

async fn health(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "ok": true,
        "stripe": state.cfg.stripe().is_some(),
        "email": if state.cfg.smtp.is_some() { "smtp" } else { "dev" },
        "ledger_view": state.cfg.ledger_view,
    }))
}

/// Answers with `user: null` rather than 401 so the shell can render the
/// signed-out state without treating it as an error.
async fn me(State(state): State<AppState>, user: MaybeUser) -> AppResult<Json<Value>> {
    let Some(user) = user.0 else {
        return Ok(Json(json!({ "user": null })));
    };
    let wallet = wallet_account(&state.db, user.id).await?;
    let balance = ledger::balance(&state.db, wallet).await?;
    let has_passkey: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM webauthn_credentials WHERE user_id = $1)")
            .bind(user.id)
            .fetch_one(&state.db)
            .await?;
    Ok(Json(json!({
        "user": user_json(&user),
        "balance_minor": balance,
        "currency": ledger::CURRENCY,
        "has_passkey": has_passkey,
    })))
}
