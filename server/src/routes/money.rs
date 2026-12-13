// nexxo-fp: 418f4c62
use std::time::Duration;

use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{
    auth::{CurrentUser, find_user_by_email, normalize_email, system_account, wallet_account},
    error::{AppError, AppResult},
    ledger::{self, CURRENCY, Leg, Posting},
    state::AppState,
};

/// One movement is capped at 10,000.00, which keeps a mistyped amount small and
/// keeps the demo clear of Stripe's test limits.
pub const MAX_AMOUNT_MINOR: i64 = 100_000_000;
const MAX_MEMO_CHARS: usize = 140;

#[derive(Deserialize)]
pub struct ListQuery {
    limit: Option<i64>,
    before: Option<i64>,
}

pub async fn list(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(query): Query<ListQuery>,
) -> AppResult<Json<Value>> {
    let wallet = wallet_account(&state.db, user.id).await?;
    let limit = query.limit.unwrap_or(50).clamp(1, 100);

    let rows = sqlx::query(
        "SELECT e.id AS entry_id, e.transaction_id, e.amount_minor, e.created_at,
                t.kind::text AS kind, t.memo, t.currency::text AS currency,
                counterparty.handle AS counterparty
         FROM ledger_entries e
         JOIN ledger_transactions t ON t.id = e.transaction_id
         LEFT JOIN ledger_entries other
                ON other.transaction_id = e.transaction_id AND other.account_id <> e.account_id
         LEFT JOIN accounts other_account ON other_account.id = other.account_id
         LEFT JOIN users counterparty ON counterparty.id = other_account.user_id
         WHERE e.account_id = $1 AND ($2::bigint IS NULL OR e.id < $2)
         ORDER BY e.id DESC
         LIMIT $3",
    )
    .bind(wallet)
    .bind(query.before)
    .bind(limit)
    .fetch_all(&state.db)
    .await?;

    let items: Vec<Value> = rows
        .iter()
        .map(|row| {
            let amount: i64 = row.get("amount_minor");
            let created_at: DateTime<Utc> = row.get("created_at");
            json!({
                "entry_id": row.get::<i64, _>("entry_id"),
                "transaction_id": row.get::<Uuid, _>("transaction_id"),
                "kind": row.get::<String, _>("kind"),
                "direction": if amount > 0 { "in" } else { "out" },
                "amount_minor": amount,
                "currency": row.get::<String, _>("currency"),
                "memo": row.get::<String, _>("memo"),
                "counterparty": row.get::<Option<String>, _>("counterparty"),
                "created_at": created_at,
            })
        })
        .collect();

    let next_cursor =
        (items.len() as i64 == limit).then(|| rows.last().map(|r| r.get::<i64, _>("entry_id")));
    Ok(Json(
        json!({ "items": items, "next_cursor": next_cursor.flatten() }),
    ))
}

#[derive(Deserialize)]
pub struct TransferBody {
    to_email: String,
    amount_minor: i64,
    memo: Option<String>,
}

pub async fn transfer(
    State(state): State<AppState>,
    user: CurrentUser,
    headers: HeaderMap,
    Json(body): Json<TransferBody>,
) -> AppResult<Response> {
    let amount = valid_amount(body.amount_minor)?;
    let memo = clean_memo(body.memo.as_deref())?;
    let key = required_idempotency_key(&headers)?;
    if !state.limits.allow(
        &format!("transfer:{}", user.id),
        20,
        Duration::from_secs(60),
    ) {
        return Err(AppError::RateLimited(60));
    }

    let to_email = normalize_email(&body.to_email)?;
    let recipient = find_user_by_email(&state.db, &to_email)
        .await?
        .ok_or_else(|| AppError::NotFound("recipient".into()))?;
    if recipient.id == user.id {
        return Err(AppError::Invalid(
            "you cannot send money to yourself".into(),
        ));
    }

    let from = wallet_account(&state.db, user.id).await?;
    let to = wallet_account(&state.db, recipient.id).await?;
    let fingerprint = ledger::fingerprint(&[
        &user.id.to_string(),
        &recipient.id.to_string(),
        &amount.to_string(),
        &memo,
    ]);

    let mut tx = state.db.begin().await?;
    let outcome = ledger::post(
        &mut tx,
        Posting {
            kind: "transfer",
            currency: CURRENCY,
            memo: &memo,
            created_by: Some(user.id),
            idempotency_key: Some(&key),
            stripe_event_id: None,
            fingerprint: Some(&fingerprint),
            legs: &[
                Leg {
                    account_id: from,
                    amount_minor: -amount,
                },
                Leg {
                    account_id: to,
                    amount_minor: amount,
                },
            ],
        },
    )
    .await?;
    tx.commit().await?;

    let balance = ledger::balance(&state.db, from).await?;
    let mut res = (
        StatusCode::CREATED,
        Json(json!({ "transaction_id": outcome.id(), "balance_minor": balance })),
    )
        .into_response();
    if outcome.replayed() {
        res.headers_mut()
            .insert("idempotent-replayed", HeaderValue::from_static("true"));
    }
    Ok(res)
}

#[derive(Deserialize)]
pub struct CreditBody {
    amount_minor: i64,
}

/// Development only: without Stripe there is no other way to get money in.
/// Refused (404) as soon as a Stripe key is configured.
pub async fn dev_credit(
    State(state): State<AppState>,
    user: CurrentUser,
    headers: HeaderMap,
    Json(body): Json<CreditBody>,
) -> AppResult<(StatusCode, Json<Value>)> {
    if !state.cfg.dev_credit_enabled() {
        return Err(AppError::NotFound("endpoint".into()));
    }
    let amount = valid_amount(body.amount_minor)?;
    let key = optional_idempotency_key(&headers)
        .unwrap_or_else(|| format!("dev-credit:{}", Uuid::new_v4()));

    let wallet = wallet_account(&state.db, user.id).await?;
    let funding = system_account(&state.db, "demo_funding", CURRENCY).await?;
    let fingerprint = ledger::fingerprint(&[&user.id.to_string(), &amount.to_string()]);

    let mut tx = state.db.begin().await?;
    let outcome = ledger::post(
        &mut tx,
        Posting {
            kind: "demo_credit",
            currency: CURRENCY,
            memo: "demo credit",
            created_by: Some(user.id),
            idempotency_key: Some(&key),
            stripe_event_id: None,
            fingerprint: Some(&fingerprint),
            legs: &[
                Leg {
                    account_id: funding,
                    amount_minor: -amount,
                },
                Leg {
                    account_id: wallet,
                    amount_minor: amount,
                },
            ],
        },
    )
    .await?;
    tx.commit().await?;

    let balance = ledger::balance(&state.db, wallet).await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "transaction_id": outcome.id(), "balance_minor": balance })),
    ))
}

pub fn valid_amount(amount_minor: i64) -> AppResult<i64> {
    if amount_minor <= 0 || amount_minor > MAX_AMOUNT_MINOR {
        return Err(AppError::Invalid(format!(
            "amount must be between 0.01 and {} {}",
            ledger::format_minor(MAX_AMOUNT_MINOR),
            CURRENCY
        )));
    }
    Ok(amount_minor)
}

pub fn clean_memo(memo: Option<&str>) -> AppResult<String> {
    let memo = memo.unwrap_or("").trim();
    if memo.chars().count() > MAX_MEMO_CHARS {
        return Err(AppError::Invalid(format!(
            "memo is longer than {MAX_MEMO_CHARS} characters"
        )));
    }
    Ok(memo.to_string())
}

pub fn required_idempotency_key(headers: &HeaderMap) -> AppResult<String> {
    optional_idempotency_key(headers)
        .ok_or_else(|| AppError::Invalid("Idempotency-Key header is required".into()))
}

pub fn optional_idempotency_key(headers: &HeaderMap) -> Option<String> {
    headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.trim().to_string())
        .filter(|v| (8..=100).contains(&v.len()))
}
