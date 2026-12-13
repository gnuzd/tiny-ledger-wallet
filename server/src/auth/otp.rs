// nexxo-fp: 02c7cd20
use std::time::Duration;

use axum::{
    Json,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use hmac::{Hmac, KeyInit, Mac};
use rand::RngExt;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::{
    auth::{create_session, find_or_create_user, normalize_email, session_cookie, user_json},
    error::{AppError, AppResult},
    state::AppState,
};

use super::email;

const CODE_TTL_MINUTES: i32 = 5;
const MAX_ATTEMPTS: i16 = 5;

#[derive(Deserialize)]
pub struct RequestBody {
    email: String,
}

#[derive(Deserialize)]
pub struct VerifyBody {
    email: String,
    code: String,
}

pub async fn request(
    State(state): State<AppState>,
    Json(body): Json<RequestBody>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let email = normalize_email(&body.email)?;

    if !state
        .limits
        .allow(&format!("otp-send:{email}"), 1, Duration::from_secs(30))
    {
        return Err(AppError::RateLimited(30));
    }
    if !state
        .limits
        .allow(&format!("otp-hour:{email}"), 5, Duration::from_secs(3600))
    {
        return Err(AppError::RateLimited(3600));
    }

    let code = format!("{:06}", rand::rng().random_range(0..1_000_000u32));
    let salt = super::random_bytes(16);
    let hash = hash_code(&salt, &code);
    let stored = format!("{}:{}", hex::encode(&salt), hex::encode(&hash));

    sqlx::query(
        "DELETE FROM otp_codes
         WHERE lower(email) = lower($1) AND (expires_at < now() OR consumed_at IS NOT NULL)",
    )
    .bind(&email)
    .execute(&state.db)
    .await?;

    sqlx::query(
        "INSERT INTO otp_codes (email, code_hash, expires_at)
         VALUES ($1, $2, now() + make_interval(mins => $3))",
    )
    .bind(&email)
    .bind(&stored)
    .bind(CODE_TTL_MINUTES)
    .execute(&state.db)
    .await?;

    match &state.cfg.smtp {
        Some(smtp) => {
            email::send_code(smtp, &email, &code)
                .await
                .map_err(|e| AppError::Internal(format!("smtp: {e}")))?;
            Ok((StatusCode::ACCEPTED, Json(json!({ "delivery": "email" }))))
        }
        None => {
            tracing::warn!(%email, code, "OTP_ECHO: sign-in code for {email} is {code}");
            Ok((
                StatusCode::ACCEPTED,
                Json(json!({ "delivery": "dev", "dev_code": code })),
            ))
        }
    }
}

pub async fn verify(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(body): Json<VerifyBody>,
) -> AppResult<Response> {
    let email = normalize_email(&body.email)?;
    if body.code.len() != 6 || !body.code.chars().all(|c| c.is_ascii_digit()) {
        return Err(AppError::Invalid("that code is invalid or expired".into()));
    }
    if !state
        .limits
        .allow(&format!("otp-check:{email}"), 8, Duration::from_secs(600))
    {
        return Err(AppError::RateLimited(600));
    }

    let row = sqlx::query_as::<_, (Uuid, String, i16)>(
        "SELECT id, code_hash, attempts FROM otp_codes
         WHERE lower(email) = lower($1) AND consumed_at IS NULL AND expires_at > now()
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(&email)
    .fetch_optional(&state.db)
    .await?;

    let Some((id, stored, attempts)) = row else {
        return Err(AppError::Invalid("that code is invalid or expired".into()));
    };
    if attempts >= MAX_ATTEMPTS {
        return Err(AppError::RateLimited(300));
    }
    sqlx::query("UPDATE otp_codes SET attempts = attempts + 1 WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;

    let valid = verify_code(&stored, &body.code);
    if !valid {
        return Err(AppError::Invalid("that code is invalid or expired".into()));
    }

    sqlx::query("UPDATE otp_codes SET consumed_at = now() WHERE lower(email) = lower($1) AND consumed_at IS NULL")
        .bind(&email)
        .execute(&state.db)
        .await?;

    let user = find_or_create_user(&state.db, &email).await?;
    let agent = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok());
    let token = create_session(&state, user.id, agent).await?;

    let mut res = Json(json!({ "user": user_json(&user) })).into_response();
    res.headers_mut()
        .insert(header::SET_COOKIE, session_cookie(&state, &token));
    Ok(res)
}

fn hash_code(salt: &[u8], code: &str) -> Vec<u8> {
    let mut mac = Hmac::<Sha256>::new_from_slice(salt).expect("HMAC accepts a key of any length");
    mac.update(code.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

fn verify_code(stored: &str, code: &str) -> bool {
    let Some((salt, expected)) = stored.split_once(':') else {
        return false;
    };
    let (Ok(salt), Ok(expected)) = (hex::decode(salt), hex::decode(expected)) else {
        return false;
    };
    let candidate = hash_code(&salt, code);
    candidate.ct_eq(&expected).into()
}
