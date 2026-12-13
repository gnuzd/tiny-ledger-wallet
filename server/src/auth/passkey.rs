// nexxo-fp: 6d307e13
use std::time::Duration;

use axum::{
    Json,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;
use webauthn_rs::prelude::{
    Passkey, PublicKeyCredential, RegisterPublicKeyCredential, Webauthn, WebauthnBuilder,
};

use crate::{
    auth::{
        CurrentUser, create_session, find_user_by_email, normalize_email, session_cookie, user_json,
    },
    config::Config,
    error::{AppError, AppResult},
    state::{AppState, ChallengeKind, ChallengeState},
};

pub fn build(cfg: &Config) -> Result<Webauthn, String> {
    WebauthnBuilder::new(&cfg.rp_id, &cfg.public_origin)
        .map_err(|e| format!("webauthn rp_id {}: {e}", cfg.rp_id))?
        .rp_name(&cfg.rp_name)
        .build()
        .map_err(|e| format!("webauthn build: {e}"))
}

#[derive(Deserialize)]
pub struct BeginLogin {
    email: String,
}

#[derive(Deserialize)]
pub struct FinishRegistration {
    challenge_id: Uuid,
    credential: RegisterPublicKeyCredential,
}

#[derive(Deserialize)]
pub struct FinishLogin {
    challenge_id: Uuid,
    credential: PublicKeyCredential,
}

/// Adding a passkey for the signed-in user. Signing in with an OTP first is
/// deliberate: it proves the email before a credential is bound to it.
pub async fn register_begin(
    State(state): State<AppState>,
    user: CurrentUser,
) -> AppResult<Json<Value>> {
    let exclude: Vec<Vec<u8>> =
        sqlx::query_scalar("SELECT credential_id FROM webauthn_credentials WHERE user_id = $1")
            .bind(user.id)
            .fetch_all(&state.db)
            .await?;

    let (options, registration) = state
        .webauthn
        .start_passkey_registration(
            user.id,
            &user.email,
            &user.handle,
            (!exclude.is_empty()).then_some(exclude),
        )
        .map_err(|e| AppError::Internal(format!("webauthn registration: {e}")))?;

    let challenge_id = state.challenges.put(
        ChallengeKind::Register(user.id),
        ChallengeState::Register(registration),
    );
    Ok(Json(
        json!({ "challenge_id": challenge_id, "options": options }),
    ))
}

pub async fn register_finish(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<FinishRegistration>,
) -> AppResult<StatusCode> {
    let (kind, stored) = state
        .challenges
        .take(body.challenge_id)
        .ok_or_else(|| AppError::Invalid("that passkey challenge expired, try again".into()))?;
    let registration = match (kind, stored) {
        (ChallengeKind::Register(user_id), ChallengeState::Register(registration))
            if user_id == user.id =>
        {
            registration
        }
        _ => return Err(AppError::Forbidden),
    };

    let passkey = state
        .webauthn
        .finish_passkey_registration(&body.credential, &registration)
        .map_err(|e| AppError::Invalid(format!("passkey rejected: {e}")))?;

    let inserted = sqlx::query(
        "INSERT INTO webauthn_credentials (user_id, credential_id, passkey)
         VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
    )
    .bind(user.id)
    .bind(passkey.cred_id())
    .bind(serde_json::to_value(&passkey).map_err(|e| AppError::Internal(format!("passkey: {e}")))?)
    .execute(&state.db)
    .await?;

    if inserted.rows_affected() == 0 {
        return Err(AppError::Invalid(
            "that authenticator is already registered".into(),
        ));
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn login_begin(
    State(state): State<AppState>,
    Json(body): Json<BeginLogin>,
) -> AppResult<Json<Value>> {
    let email = normalize_email(&body.email)?;
    if !state.limits.allow(
        &format!("passkey-begin:{email}"),
        10,
        Duration::from_secs(300),
    ) {
        return Err(AppError::RateLimited(300));
    }

    let user = find_user_by_email(&state.db, &email)
        .await?
        .ok_or_else(|| AppError::NotFound("account".into()))?;

    let stored: Vec<Value> =
        sqlx::query_scalar("SELECT passkey FROM webauthn_credentials WHERE user_id = $1")
            .bind(user.id)
            .fetch_all(&state.db)
            .await?;
    let passkeys: Vec<Passkey> = stored
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect();
    if passkeys.is_empty() {
        return Err(AppError::NotFound("passkey for that account".into()));
    }

    let (options, authentication) = state
        .webauthn
        .start_passkey_authentication(&passkeys)
        .map_err(|e| AppError::Internal(format!("webauthn authentication: {e}")))?;

    let challenge_id = state.challenges.put(
        ChallengeKind::Login(user.id),
        ChallengeState::Login(authentication),
    );
    Ok(Json(
        json!({ "challenge_id": challenge_id, "options": options }),
    ))
}

pub async fn login_finish(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    Json(body): Json<FinishLogin>,
) -> AppResult<Response> {
    let (kind, stored) = state
        .challenges
        .take(body.challenge_id)
        .ok_or_else(|| AppError::Invalid("that passkey challenge expired, try again".into()))?;
    let (user_id, authentication) = match (kind, stored) {
        (ChallengeKind::Login(user_id), ChallengeState::Login(authentication)) => {
            (user_id, authentication)
        }
        _ => return Err(AppError::Forbidden),
    };

    let result = state
        .webauthn
        .finish_passkey_authentication(&body.credential, &authentication)
        .map_err(|e| AppError::Invalid(format!("passkey rejected: {e}")))?;
    if !result.user_verified() {
        return Err(AppError::Forbidden);
    }

    let row = sqlx::query_as::<_, (Uuid, Value)>(
        "SELECT id, passkey FROM webauthn_credentials WHERE user_id = $1 AND credential_id = $2",
    )
    .bind(user_id)
    .bind(result.cred_id())
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("passkey".into()))?;

    if result.needs_update()
        && let Ok(mut passkey) = serde_json::from_value::<Passkey>(row.1)
        && passkey.update_credential(&result).is_some()
    {
        sqlx::query(
            "UPDATE webauthn_credentials SET passkey = $1, last_used_at = now() WHERE id = $2",
        )
        .bind(serde_json::to_value(&passkey).map_err(|e| AppError::Internal(e.to_string()))?)
        .bind(row.0)
        .execute(&state.db)
        .await?;
    } else {
        sqlx::query("UPDATE webauthn_credentials SET last_used_at = now() WHERE id = $1")
            .bind(row.0)
            .execute(&state.db)
            .await?;
    }

    let (id, email, handle) = sqlx::query_as::<_, (Uuid, String, String)>(
        "SELECT id, email, handle FROM users WHERE id = $1",
    )
    .bind(user_id)
    .fetch_one(&state.db)
    .await?;
    let user = CurrentUser { id, email, handle };

    let agent = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok());
    let token = create_session(&state, user.id, agent).await?;

    let mut res = Json(json!({ "user": user_json(&user) })).into_response();
    res.headers_mut()
        .insert(header::SET_COOKIE, session_cookie(&state, &token));
    Ok(res)
}
