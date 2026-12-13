// nexxo-fp: 0f224630
use axum::{
    Router,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::post,
};
use serde_json::json;

use crate::{
    auth::{self as auth_core, session_token, token_hash},
    error::{AppError, AppResult},
    state::AppState,
};

pub use auth_core::passkey;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/otp/request", post(auth_core::otp::request))
        .route("/otp/verify", post(auth_core::otp::verify))
        .route("/passkey/register/begin", post(passkey::register_begin))
        .route("/passkey/register/finish", post(passkey::register_finish))
        .route("/passkey/login/begin", post(passkey::login_begin))
        .route("/passkey/login/finish", post(passkey::login_finish))
        .route("/logout", post(logout))
}

pub async fn logout(State(state): State<AppState>, headers: HeaderMap) -> AppResult<Response> {
    let token = session_token(&headers).ok_or(AppError::Unauthenticated)?;
    sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
        .bind(token_hash(&token))
        .execute(&state.db)
        .await?;
    let mut res = (StatusCode::NO_CONTENT, axum::Json(json!({}))).into_response();
    res.headers_mut()
        .insert(header::SET_COOKIE, auth_core::clear_cookie(&state));
    Ok(res)
}
