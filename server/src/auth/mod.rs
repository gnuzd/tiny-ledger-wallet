// nexxo-fp: 31489a6d
use axum::{
    extract::FromRequestParts,
    http::{HeaderValue, header, request::Parts},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::RngExt;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    error::{AppError, AppResult},
    state::AppState,
};

pub mod email;
pub mod otp;
pub mod passkey;

pub const SESSION_COOKIE: &str = "session";

#[derive(Debug, Clone)]
pub struct CurrentUser {
    pub id: Uuid,
    pub email: String,
    pub handle: String,
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        MaybeUser::from_request_parts(parts, state)
            .await?
            .0
            .ok_or(AppError::Unauthenticated)
    }
}

#[derive(Debug, Clone)]
pub struct MaybeUser(pub Option<CurrentUser>);

impl FromRequestParts<AppState> for MaybeUser {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let Some(token) = cookie(&parts.headers, SESSION_COOKIE) else {
            return Ok(Self(None));
        };
        let hash = token_hash(&token);
        let row = sqlx::query_as::<_, (Uuid, String, String)>(
            "SELECT u.id, u.email, u.handle
             FROM sessions s JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = $1 AND s.expires_at > now()",
        )
        .bind(&hash)
        .fetch_optional(&state.db)
        .await?;

        let Some((id, email, handle)) = row else {
            return Ok(Self(None));
        };
        let db = state.db.clone();
        tokio::spawn(async move {
            let _ = sqlx::query("UPDATE sessions SET last_seen_at = now() WHERE token_hash = $1")
                .bind(hash)
                .execute(&db)
                .await;
        });

        Ok(Self(Some(CurrentUser { id, email, handle })))
    }
}

pub fn user_json(user: &CurrentUser) -> serde_json::Value {
    serde_json::json!({ "id": user.id, "email": user.email, "handle": user.handle })
}

pub async fn create_session(
    state: &AppState,
    user_id: Uuid,
    user_agent: Option<&str>,
) -> AppResult<String> {
    let token = random_token();
    let hash = token_hash(&token);
    sqlx::query(
        "INSERT INTO sessions (user_id, token_hash, user_agent, expires_at)
         VALUES ($1, $2, $3, now() + make_interval(days => $4))",
    )
    .bind(user_id)
    .bind(&hash)
    .bind(user_agent.map(|a| a.chars().take(200).collect::<String>()))
    .bind(state.cfg.session_ttl_days)
    .execute(&state.db)
    .await?;
    Ok(token)
}

pub fn session_cookie(state: &AppState, token: &str) -> HeaderValue {
    cookie_header(
        token,
        state.cfg.session_ttl_days * 86_400,
        state.cfg.secure_cookies,
    )
}

pub fn clear_cookie(state: &AppState) -> HeaderValue {
    cookie_header("", 0, state.cfg.secure_cookies)
}

fn cookie_header(value: &str, max_age: i32, secure: bool) -> HeaderValue {
    let secure = if secure { "; Secure" } else { "" };
    format!("{SESSION_COOKIE}={value}; HttpOnly; SameSite=Lax; Path=/; Max-Age={max_age}{secure}")
        .parse()
        .expect("cookie header is valid")
}

pub fn session_token(headers: &axum::http::HeaderMap) -> Option<String> {
    cookie(headers, SESSION_COOKIE)
}

fn cookie(headers: &axum::http::HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
        .filter(|v| !v.is_empty())
}

pub fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

pub fn random_token() -> String {
    URL_SAFE_NO_PAD.encode(random_bytes(32))
}

pub fn random_bytes(len: usize) -> Vec<u8> {
    let mut buf = vec![0u8; len];
    rand::rng().fill(&mut buf);
    buf
}

pub fn normalize_email(raw: &str) -> AppResult<String> {
    let email = raw.trim().to_ascii_lowercase();
    let valid = email.len() <= 254
        && email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty() && domain.contains('.') && !domain.contains('@')
        });
    if !valid {
        return Err(AppError::Invalid(
            "that does not look like an email address".into(),
        ));
    }
    Ok(email)
}

/// Finds the user for this email, creating one with a free handle.
pub async fn find_or_create_user(db: &PgPool, email: &str) -> AppResult<CurrentUser> {
    if let Some(user) = find_user_by_email(db, email).await? {
        return Ok(user);
    }
    let base = handle_base(email);
    for attempt in 0..6 {
        let handle = if attempt == 0 {
            base.clone()
        } else {
            format!("{base}-{}", hex::encode(random_bytes(2)))
        };
        let inserted = sqlx::query_as::<_, (Uuid, String, String)>(
            "INSERT INTO users (email, handle) VALUES ($1, $2)
             ON CONFLICT DO NOTHING
             RETURNING id, email, handle",
        )
        .bind(email)
        .bind(&handle)
        .fetch_optional(db)
        .await?;
        if let Some((id, email, handle)) = inserted {
            let account = sqlx::query_scalar::<_, Uuid>(
                "INSERT INTO accounts (kind, user_id, currency) VALUES ('user_wallet', $1, $2) RETURNING id",
            )
            .bind(id)
            .bind(crate::ledger::CURRENCY)
            .fetch_one(db)
            .await?;
            tracing::info!(%account, %handle, "created wallet");
            return Ok(CurrentUser { id, email, handle });
        }
        // The email lost the race to a parallel request: use the winner's row.
        if let Some(user) = find_user_by_email(db, email).await? {
            return Ok(user);
        }
    }
    Err(AppError::Internal("could not allocate a handle".into()))
}

pub async fn find_user_by_email(db: &PgPool, email: &str) -> AppResult<Option<CurrentUser>> {
    let row = sqlx::query_as::<_, (Uuid, String, String)>(
        "SELECT id, email, handle FROM users WHERE lower(email) = lower($1)",
    )
    .bind(email)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(id, email, handle)| CurrentUser { id, email, handle }))
}

pub async fn wallet_account(db: &PgPool, user_id: Uuid) -> AppResult<Uuid> {
    sqlx::query_scalar("SELECT id FROM accounts WHERE user_id = $1 AND kind = 'user_wallet'")
        .bind(user_id)
        .fetch_optional(db)
        .await?
        .ok_or(AppError::NotFound("wallet".into()))
}

pub async fn system_account(db: &PgPool, kind: &str, currency: &str) -> AppResult<Uuid> {
    sqlx::query_scalar("SELECT id FROM accounts WHERE kind = $1::account_kind AND currency = $2")
        .bind(kind)
        .bind(currency)
        .fetch_optional(db)
        .await?
        .ok_or_else(|| AppError::Internal(format!("missing system account {kind}/{currency}")))
}

fn handle_base(email: &str) -> String {
    let local = email.split('@').next().unwrap_or("user");
    let cleaned: String = local
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .take(16)
        .collect::<String>()
        .to_ascii_lowercase();
    if cleaned.len() >= 3 {
        cleaned
    } else {
        format!("user{cleaned}")
    }
}
