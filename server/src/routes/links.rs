// nexxo-fp: b57ee37a
use std::time::Duration;

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{
    auth::{CurrentUser, random_bytes, wallet_account},
    error::{AppError, AppResult},
    ledger::{self, CURRENCY, Leg, Posting},
    routes::{
        money::{clean_memo, required_idempotency_key, valid_amount},
        origin,
        stripe::{SyncBody, create_checkout_session, session_is_paid, settle_checkout},
    },
    state::AppState,
};

const SLUG_ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";

fn new_slug() -> String {
    random_bytes(9)
        .into_iter()
        .map(|byte| SLUG_ALPHABET[byte as usize % SLUG_ALPHABET.len()] as char)
        .collect()
}

#[derive(Deserialize)]
pub struct CreateBody {
    amount_minor: i64,
    memo: Option<String>,
}

pub async fn create(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<CreateBody>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let amount = valid_amount(body.amount_minor)?;
    let memo = clean_memo(body.memo.as_deref())?;

    for _ in 0..3 {
        let slug = new_slug();
        let inserted: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO payment_links (owner_user_id, slug, amount_minor, currency, memo)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (slug) DO NOTHING
             RETURNING id",
        )
        .bind(user.id)
        .bind(&slug)
        .bind(amount)
        .bind(CURRENCY)
        .bind(&memo)
        .fetch_optional(&state.db)
        .await?;

        if inserted.is_some() {
            return Ok((
                StatusCode::CREATED,
                Json(json!({
                    "slug": slug,
                    "url": format!("{}/pay/{}", origin(&state), slug),
                    "amount_minor": amount,
                    "currency": CURRENCY,
                    "memo": memo,
                    "status": "open",
                })),
            ));
        }
    }
    Err(AppError::Internal("could not allocate a link slug".into()))
}

pub async fn list(State(state): State<AppState>, user: CurrentUser) -> AppResult<Json<Value>> {
    let rows = sqlx::query(
        "SELECT slug, amount_minor, currency::text AS currency, memo, status::text AS status,
                created_at, paid_at
         FROM payment_links WHERE owner_user_id = $1
         ORDER BY created_at DESC LIMIT 100",
    )
    .bind(user.id)
    .fetch_all(&state.db)
    .await?;

    let items: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "slug": row.get::<String, _>("slug"),
                "url": format!("{}/pay/{}", origin(&state), row.get::<String, _>("slug")),
                "amount_minor": row.get::<i64, _>("amount_minor"),
                "currency": row.get::<String, _>("currency"),
                "memo": row.get::<String, _>("memo"),
                "status": row.get::<String, _>("status"),
                "created_at": row.get::<DateTime<Utc>, _>("created_at"),
                "paid_at": row.get::<Option<DateTime<Utc>>, _>("paid_at"),
            })
        })
        .collect();
    Ok(Json(json!({ "items": items })))
}

pub async fn cancel(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(slug): Path<String>,
) -> AppResult<StatusCode> {
    let row = sqlx::query(
        "SELECT owner_user_id, status::text AS status FROM payment_links WHERE slug = $1",
    )
    .bind(&slug)
    .fetch_optional(&state.db)
    .await?;
    let Some(row) = row else {
        return Err(AppError::NotFound("payment link".into()));
    };
    if row.get::<Uuid, _>("owner_user_id") != user.id {
        return Err(AppError::NotFound("payment link".into()));
    }
    if row.get::<String, _>("status") != "open" {
        return Err(AppError::LinkNotOpen);
    }
    sqlx::query(
        "UPDATE payment_links SET status = 'cancelled' WHERE slug = $1 AND status = 'open'",
    )
    .bind(&slug)
    .execute(&state.db)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn public_view(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> AppResult<Json<Value>> {
    let row = sqlx::query(
        "SELECT l.slug, l.memo, l.amount_minor, l.currency::text AS currency,
                l.status::text AS status, u.handle AS owner_handle
         FROM payment_links l JOIN users u ON u.id = l.owner_user_id
         WHERE l.slug = $1",
    )
    .bind(&slug)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("payment link".into()))?;

    Ok(Json(json!({
        "slug": row.get::<String, _>("slug"),
        "memo": row.get::<String, _>("memo"),
        "amount_minor": row.get::<i64, _>("amount_minor"),
        "currency": row.get::<String, _>("currency"),
        "status": row.get::<String, _>("status"),
        "owner_handle": row.get::<String, _>("owner_handle"),
    })))
}

/// Anyone with the link can pay by card, no account needed.
pub async fn pay_card(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let row = sqlx::query(
        "SELECT id, amount_minor, status::text AS status FROM payment_links WHERE slug = $1",
    )
    .bind(&slug)
    .fetch_optional(&state.db)
    .await?
    .ok_or_else(|| AppError::NotFound("payment link".into()))?;
    if row.get::<String, _>("status") != "open" {
        return Err(AppError::LinkNotOpen);
    }
    if state.cfg.stripe().is_none() {
        return Err(AppError::StripeNotConfigured);
    }

    let checkout_id = Uuid::new_v4();
    let amount: i64 = row.get("amount_minor");
    let (session_id, url) = create_checkout_session(
        &state,
        checkout_id,
        amount,
        "Payment link",
        &format!(
            "{}/pay/{}?paid=1&session_id={{CHECKOUT_SESSION_ID}}",
            origin(&state),
            slug
        ),
        &format!("{}/pay/{}?cancelled=1", origin(&state), slug),
    )
    .await?;

    sqlx::query(
        "INSERT INTO checkouts (id, link_id, amount_minor, currency, stripe_session_id)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(checkout_id)
    .bind(row.get::<Uuid, _>("id"))
    .bind(amount)
    .bind(CURRENCY)
    .bind(&session_id)
    .execute(&state.db)
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(json!({ "session_id": session_id, "checkout_url": url })),
    ))
}

/// The anonymous payer's browser comes back from Stripe. The webhook is the
/// canonical path; this exists so a card payment still settles when no public
/// webhook URL is configured.
pub async fn sync_card(
    State(state): State<AppState>,
    Path(slug): Path<String>,
    Json(body): Json<SyncBody>,
) -> AppResult<Json<Value>> {
    // The session id came from Stripe, but the slug must still own it.
    let settled: Option<bool> = sqlx::query_scalar(
        "SELECT c.status = 'paid' FROM checkouts c
         JOIN payment_links l ON l.id = c.link_id
         WHERE c.stripe_session_id = $1 AND l.slug = $2",
    )
    .bind(&body.session_id)
    .bind(&slug)
    .fetch_optional(&state.db)
    .await?;
    if settled.is_none() {
        return Err(AppError::NotFound("checkout".into()));
    }

    // One Stripe call inside the unpaid window; replays cost nothing.
    if settled == Some(false) && session_is_paid(&state, &body.session_id).await? {
        let _ = settle_checkout(&state, &body.session_id, None)
            .await
            .inspect_err(|e| tracing::error!(error = %e, "card payment could not be settled"));
    }

    let status: String =
        sqlx::query_scalar("SELECT status::text FROM payment_links WHERE slug = $1")
            .bind(&slug)
            .fetch_one(&state.db)
            .await?;
    Ok(Json(json!({ "status": status })))
}

/// Paying a link from the wallet: one transaction posts the transfer and flips
/// the link to paid, so the two can never disagree.
pub async fn pay_wallet(
    State(state): State<AppState>,
    user: CurrentUser,
    headers: HeaderMap,
    Path(slug): Path<String>,
) -> AppResult<Response> {
    let key = required_idempotency_key(&headers)?;
    if !state.limits.allow(
        &format!("link-pay:{}", user.id),
        20,
        Duration::from_secs(60),
    ) {
        return Err(AppError::RateLimited(60));
    }

    let mut tx = state.db.begin().await?;
    let link = sqlx::query(
        "SELECT id, owner_user_id, amount_minor, memo, status::text AS status
         FROM payment_links WHERE slug = $1 FOR UPDATE",
    )
    .bind(&slug)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("payment link".into()))?;

    let link_id: Uuid = link.get("id");
    let owner: Uuid = link.get("owner_user_id");

    // A retry with the key that already paid this link returns the first result
    // instead of "link is no longer open".
    let fingerprint = ledger::fingerprint(&[&link_id.to_string(), &user.id.to_string()]);
    if let Some((existing, stored)) = sqlx::query_as::<_, (Uuid, Option<String>)>(
        "SELECT id, request_fingerprint FROM ledger_transactions
         WHERE idempotency_key = $1 AND created_by = $2",
    )
    .bind(&key)
    .bind(user.id)
    .fetch_optional(&mut *tx)
    .await?
    {
        if stored.as_deref() != Some(fingerprint.as_str()) {
            return Err(AppError::IdempotencyConflict);
        }
        tx.rollback().await?;
        let wallet = wallet_account(&state.db, user.id).await?;
        let balance = ledger::balance(&state.db, wallet).await?;
        return Ok((
            StatusCode::CREATED,
            Json(json!({ "transaction_id": existing, "balance_minor": balance })),
        )
            .into_response());
    }

    if link.get::<String, _>("status") != "open" {
        return Err(AppError::LinkNotOpen);
    }
    if owner == user.id {
        return Err(AppError::Invalid("that is your own payment link".into()));
    }

    let amount: i64 = link.get("amount_minor");
    let memo: String = link.get("memo");
    let payer = wallet_account(&state.db, user.id).await?;
    let payee = wallet_account(&state.db, owner).await?;
    let note = if memo.is_empty() {
        format!("paid link {slug}")
    } else {
        memo
    };

    let posted = ledger::post(
        &mut tx,
        Posting {
            kind: "link_wallet",
            currency: CURRENCY,
            memo: &note,
            created_by: Some(user.id),
            idempotency_key: Some(&key),
            stripe_event_id: None,
            fingerprint: Some(&fingerprint),
            legs: &[
                Leg {
                    account_id: payer,
                    amount_minor: -amount,
                },
                Leg {
                    account_id: payee,
                    amount_minor: amount,
                },
            ],
        },
    )
    .await?;

    sqlx::query("UPDATE payment_links SET status = 'paid', paid_at = now(), paid_transaction_id = $2 WHERE id = $1")
        .bind(link_id)
        .bind(posted.id())
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    let balance = ledger::balance(&state.db, payer).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "transaction_id": posted.id(), "balance_minor": balance })),
    )
        .into_response())
}
