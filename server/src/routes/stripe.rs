// nexxo-fp: 63faa97b
use std::time::Duration;

use axum::{
    Json,
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
};
use chrono::Utc;
use hmac::{Hmac, KeyInit, Mac};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::{
    auth::{CurrentUser, system_account, wallet_account},
    error::{AppError, AppResult},
    ledger::{self, CURRENCY, Leg, Posting},
    routes::{money::valid_amount, origin},
    state::AppState,
};

const STRIPE_API: &str = "https://api.stripe.com/v1";

#[derive(Deserialize)]
pub struct TopupBody {
    amount_minor: i64,
}

pub async fn create_topup(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<TopupBody>,
) -> AppResult<(StatusCode, Json<Value>)> {
    if state.cfg.stripe().is_none() {
        return Err(AppError::StripeNotConfigured);
    }
    let amount = valid_amount(body.amount_minor)?;
    let checkout_id = Uuid::new_v4();

    let (session_id, url) = create_checkout_session(
        &state,
        checkout_id,
        amount,
        "Wallet top up",
        &format!(
            "{}/wallet?topup=done&session_id={{CHECKOUT_SESSION_ID}}",
            origin(&state)
        ),
        &format!("{}/wallet?topup=cancelled", origin(&state)),
    )
    .await?;

    sqlx::query(
        "INSERT INTO checkouts (id, user_id, amount_minor, currency, stripe_session_id)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(checkout_id)
    .bind(user.id)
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

#[derive(Deserialize)]
pub struct SyncBody {
    pub(crate) session_id: String,
}

/// Asks Stripe whether a Checkout session is actually paid.
pub(crate) async fn session_is_paid(state: &AppState, session_id: &str) -> AppResult<bool> {
    let key = state.cfg.stripe().ok_or(AppError::StripeNotConfigured)?;
    let session = state
        .http
        .get(format!("{STRIPE_API}/checkout/sessions/{session_id}"))
        .bearer_auth(key)
        .send()
        .await?
        .error_for_status()
        .map_err(|e| AppError::Invalid(format!("stripe lookup failed: {e}")))?
        .json::<Value>()
        .await?;
    Ok(session["payment_status"].as_str() == Some("paid"))
}

/// Called when the browser returns from Stripe. The webhook is the canonical
/// path; this exists so a local checkout settles without a public URL.
pub async fn sync_topup(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(body): Json<SyncBody>,
) -> AppResult<Json<Value>> {
    let owner: Option<Uuid> = sqlx::query_scalar(
        "SELECT user_id FROM checkouts WHERE stripe_session_id = $1 AND user_id IS NOT NULL",
    )
    .bind(&body.session_id)
    .fetch_optional(&state.db)
    .await?
    .flatten();
    if owner != Some(user.id) {
        return Err(AppError::NotFound("checkout".into()));
    }

    let paid = session_is_paid(&state, &body.session_id).await?;
    if paid {
        settle_checkout(&state, &body.session_id, None).await?;
    }

    let wallet = wallet_account(&state.db, user.id).await?;
    let balance = ledger::balance(&state.db, wallet).await?;
    Ok(Json(json!({
        "status": if paid { "paid" } else { "pending" },
        "balance_minor": balance,
    })))
}

pub async fn webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<StatusCode> {
    let secret = state
        .cfg
        .stripe_webhook_secret
        .as_deref()
        .ok_or(AppError::WebhookDisabled)?;
    let signature = headers
        .get("stripe-signature")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| AppError::Invalid("Stripe-Signature header is missing".into()))?;
    verify_signature(secret, signature, &body, 300)?;

    let event: Value = serde_json::from_slice(&body)
        .map_err(|e| AppError::Invalid(format!("webhook body is not JSON: {e}")))?;
    let kind = event["type"].as_str().unwrap_or_default();

    match kind {
        "checkout.session.completed" | "checkout.session.async_payment_succeeded" => {
            let session = &event["data"]["object"];
            // Delayed methods (e.g. bank debits) arrive later with payment_status=unpaid.
            if session["payment_status"].as_str() != Some("paid") {
                tracing::info!(event = %event["id"], "checkout completed but not paid yet");
                return Ok(StatusCode::OK);
            }
            let session_id = session["id"]
                .as_str()
                .ok_or_else(|| AppError::Invalid("event has no session id".into()))?;
            let event_id = event["id"].as_str();
            settle_checkout(&state, session_id, event_id).await?;
        }
        other => tracing::info!(kind = other, "ignoring stripe event"),
    }
    Ok(StatusCode::OK)
}

/// Posts the ledger entries for a paid Checkout session, once. The row lock on
/// `checkouts` is what makes webhook retries and the sync fallback safe together.
pub async fn settle_checkout(
    state: &AppState,
    stripe_session_id: &str,
    event_id: Option<&str>,
) -> AppResult<Option<Uuid>> {
    let mut tx = state.db.begin().await?;
    let row = sqlx::query(
        "SELECT id, user_id, link_id, amount_minor, currency::text AS currency,
                status, transaction_id
         FROM checkouts WHERE stripe_session_id = $1 FOR UPDATE",
    )
    .bind(stripe_session_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound("checkout".into()))?;

    use sqlx::Row;
    let checkout_id: Uuid = row.get("id");
    let status: String = row.get("status");
    let amount: i64 = row.get("amount_minor");
    let currency: String = row.get("currency");
    let user_id: Option<Uuid> = row.get("user_id");
    let link_id: Option<Uuid> = row.get("link_id");

    if status == "paid" {
        let existing: Option<Uuid> = row.get("transaction_id");
        return Ok(existing);
    }

    let (target_user, kind, memo) = match link_id {
        Some(link_id) => {
            let owner: Uuid =
                sqlx::query_scalar("SELECT owner_user_id FROM payment_links WHERE id = $1")
                    .bind(link_id)
                    .fetch_one(&mut *tx)
                    .await?;
            let link_status: String = sqlx::query_scalar(
                "SELECT status::text FROM payment_links WHERE id = $1 FOR UPDATE",
            )
            .bind(link_id)
            .fetch_one(&mut *tx)
            .await?;
            if link_status != "open" {
                // The link was settled by the wallet before this card payment
                // landed: never credit twice. Flag it for a manual refund.
                sqlx::query("UPDATE checkouts SET status = 'expired' WHERE id = $1")
                    .bind(checkout_id)
                    .execute(&mut *tx)
                    .await?;
                tx.commit().await?;
                tracing::error!(
                    %stripe_session_id,
                    %link_id,
                    "card payment landed on an already paid link: refund it in Stripe"
                );
                return Err(AppError::LinkNotOpen);
            }
            (owner, "link_card", "paid by card".to_string())
        }
        None => (
            user_id.ok_or_else(|| AppError::Internal("checkout has no target".into()))?,
            "topup",
            "topped up by card".to_string(),
        ),
    };

    let target = wallet_account(&state.db, target_user).await?;
    let clearing = system_account(&state.db, "stripe_clearing", &currency).await?;
    let fingerprint = ledger::fingerprint(&["stripe", stripe_session_id]);
    let payer_note = format!("{memo}  ·  {stripe_session_id}");

    let posted = ledger::post(
        &mut tx,
        Posting {
            kind,
            currency: &currency,
            memo: &payer_note,
            created_by: None,
            idempotency_key: None,
            stripe_event_id: event_id,
            fingerprint: Some(&fingerprint),
            legs: &[
                Leg {
                    account_id: clearing,
                    amount_minor: -amount,
                },
                Leg {
                    account_id: target,
                    amount_minor: amount,
                },
            ],
        },
    )
    .await?;

    sqlx::query(
        "UPDATE checkouts SET status = 'paid', paid_at = now(), transaction_id = $2 WHERE id = $1",
    )
    .bind(checkout_id)
    .bind(posted.id())
    .execute(&mut *tx)
    .await?;

    if let Some(link_id) = link_id {
        sqlx::query(
            "UPDATE payment_links SET status = 'paid', paid_at = now(), paid_transaction_id = $2 WHERE id = $1",
        )
        .bind(link_id)
        .bind(posted.id())
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    tracing::info!(%stripe_session_id, transaction = %posted.id(), "card payment settled");
    Ok(Some(posted.id()))
}

pub(crate) async fn create_checkout_session(
    state: &AppState,
    checkout_id: Uuid,
    amount: i64,
    item_name: &str,
    success_url: &str,
    cancel_url: &str,
) -> AppResult<(String, String)> {
    let key = state.cfg.stripe().ok_or(AppError::StripeNotConfigured)?;
    let currency = CURRENCY.to_ascii_lowercase();
    let form = vec![
        ("mode", "payment".to_string()),
        ("success_url", success_url.to_string()),
        ("cancel_url", cancel_url.to_string()),
        ("client_reference_id", checkout_id.to_string()),
        ("metadata[checkout_id]", checkout_id.to_string()),
        ("line_items[0][quantity]", "1".to_string()),
        ("line_items[0][price_data][currency]", currency),
        ("line_items[0][price_data][unit_amount]", amount.to_string()),
        (
            "line_items[0][price_data][product_data][name]",
            item_name.to_string(),
        ),
        // Stripe enables Managed Payments on new accounts, and that demands a
        // product tax code. A wallet top-up is a transfer, not a taxable sale.
        ("managed_payments[enabled]", "false".to_string()),
    ];

    let res = state
        .http
        .post(format!("{STRIPE_API}/checkout/sessions"))
        .bearer_auth(key)
        .timeout(Duration::from_secs(15))
        .form(&form)
        .send()
        .await?;

    let status = res.status();
    let body: Value = res.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        let message = body["error"]["message"]
            .as_str()
            .unwrap_or("Stripe rejected the checkout session");
        return Err(AppError::Invalid(format!("stripe: {message}")));
    }

    let session_id = body["id"]
        .as_str()
        .ok_or_else(|| AppError::Internal("stripe response has no id".into()))?
        .to_string();
    let url = body["url"]
        .as_str()
        .ok_or_else(|| AppError::Internal("stripe response has no url".into()))?
        .to_string();
    Ok((session_id, url))
}

fn verify_signature(
    secret: &str,
    header: &str,
    payload: &[u8],
    tolerance_seconds: i64,
) -> AppResult<()> {
    let mut timestamp = None;
    let mut given: Vec<String> = Vec::new();
    for part in header.split(',') {
        match part.trim().split_once('=') {
            Some(("t", v)) => timestamp = v.parse::<i64>().ok(),
            Some(("v1", v)) => given.push(v.to_string()),
            _ => {}
        }
    }
    let timestamp =
        timestamp.ok_or_else(|| AppError::Invalid("Stripe-Signature has no timestamp".into()))?;
    if (Utc::now().timestamp() - timestamp).abs() > tolerance_seconds {
        return Err(AppError::Invalid(
            "Stripe-Signature timestamp is outside the tolerance".into(),
        ));
    }
    if given.is_empty() {
        return Err(AppError::Invalid(
            "Stripe-Signature has no v1 signature".into(),
        ));
    }

    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes())
        .map_err(|e| AppError::Internal(format!("webhook secret: {e}")))?;
    mac.update(timestamp.to_string().as_bytes());
    mac.update(b".");
    mac.update(payload);
    let expected = mac.finalize().into_bytes();

    let valid = given.iter().any(|signature| {
        hex::decode(signature)
            .map(|bytes| bool::from(bytes.ct_eq(&expected)))
            .unwrap_or(false)
    });
    if valid {
        Ok(())
    } else {
        Err(AppError::Forbidden)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sign(secret: &str, timestamp: i64, payload: &[u8]) -> String {
        let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("key");
        mac.update(timestamp.to_string().as_bytes());
        mac.update(b".");
        mac.update(payload);
        hex::encode(mac.finalize().into_bytes())
    }

    #[test]
    fn accepts_a_signature_it_issued() {
        let secret = "whsec_test";
        let timestamp = Utc::now().timestamp();
        let payload = br#"{"id":"evt_1"}"#;
        let header = format!("t={timestamp},v1={}", sign(secret, timestamp, payload));
        assert!(verify_signature(secret, &header, payload, 300).is_ok());
    }

    #[test]
    fn rejects_a_tampered_payload() {
        let secret = "whsec_test";
        let timestamp = Utc::now().timestamp();
        let header = format!("t={timestamp},v1={}", sign(secret, timestamp, b"{}"));
        assert!(verify_signature(secret, &header, b"{\"id\":\"evt_2\"}", 300).is_err());
    }

    #[test]
    fn rejects_a_stale_timestamp() {
        let secret = "whsec_test";
        let timestamp = Utc::now().timestamp() - 3600;
        let header = format!("t={timestamp},v1={}", sign(secret, timestamp, b"{}"));
        assert!(verify_signature(secret, &header, b"{}", 300).is_err());
    }
}
