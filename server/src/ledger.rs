// nexxo-fp: 87d8b5f2
use std::collections::BTreeMap;

use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

use crate::error::{AppError, AppResult};

/// The only currency the deployment accepts. Adding another means seeding its
/// system accounts and teaching Stripe about it, not just accepting a string.
pub const CURRENCY: &str = "USD";

#[derive(Debug, Clone, Copy)]
pub struct Leg {
    pub account_id: Uuid,
    pub amount_minor: i64,
}

pub struct Posting<'a> {
    pub kind: &'a str,
    pub currency: &'a str,
    pub memo: &'a str,
    pub created_by: Option<Uuid>,
    pub idempotency_key: Option<&'a str>,
    pub stripe_event_id: Option<&'a str>,
    /// Hash of the request that produced this transaction, so a reused
    /// idempotency key with a different body is rejected instead of silently
    /// returning the old result.
    pub fingerprint: Option<&'a str>,
    pub legs: &'a [Leg],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostOutcome {
    Created(Uuid),
    Replayed(Uuid),
}

impl PostOutcome {
    pub fn id(self) -> Uuid {
        match self {
            Self::Created(id) | Self::Replayed(id) => id,
        }
    }

    pub fn replayed(self) -> bool {
        matches!(self, Self::Replayed(_))
    }
}

/// Posts a balanced transaction. Callers pass their own transaction so the
/// ledger write shares atomicity with whatever else it settles.
pub async fn post(tx: &mut Transaction<'_, Postgres>, p: Posting<'_>) -> AppResult<PostOutcome> {
    if p.legs.len() < 2 {
        return Err(AppError::Invalid(
            "a transaction needs at least two legs".into(),
        ));
    }
    let mut deltas: BTreeMap<Uuid, i64> = BTreeMap::new();
    for leg in p.legs {
        if leg.amount_minor == 0 {
            return Err(AppError::Invalid("zero-amount legs are not allowed".into()));
        }
        *deltas.entry(leg.account_id).or_default() += leg.amount_minor;
    }
    deltas.retain(|_, delta| *delta != 0);
    if deltas.values().sum::<i64>() != 0 {
        return Err(AppError::Invalid(
            "legs must sum to zero in the transaction currency".into(),
        ));
    }

    // A savepoint, because a unique violation poisons the whole transaction:
    // rolling back to here leaves the caller's transaction usable and the
    // failed insert invisible.
    sqlx::query("SAVEPOINT ledger_post")
        .execute(&mut **tx)
        .await?;

    let inserted = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO ledger_transactions
            (kind, currency, memo, created_by, idempotency_key, stripe_event_id, request_fingerprint)
         VALUES ($1::txn_kind, $2, $3, $4, $5, $6, $7)
         RETURNING id",
    )
    .bind(p.kind)
    .bind(p.currency)
    .bind(p.memo)
    .bind(p.created_by)
    .bind(p.idempotency_key)
    .bind(p.stripe_event_id)
    .bind(p.fingerprint)
    .fetch_one(&mut **tx)
    .await;

    let txn_id = match inserted {
        Ok(id) => {
            sqlx::query("RELEASE SAVEPOINT ledger_post")
                .execute(&mut **tx)
                .await?;
            id
        }
        // A unique violation is a replay: same key or same Stripe event.
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
            sqlx::query("ROLLBACK TO SAVEPOINT ledger_post")
                .execute(&mut **tx)
                .await?;
            return replay(
                tx,
                p.created_by,
                p.idempotency_key,
                p.stripe_event_id,
                p.fingerprint,
            )
            .await;
        }
        Err(e) => return Err(e.into()),
    };

    // Lock every account in id order so two transfers touching the same pair
    // can never deadlock, then check the balance under that lock.
    let ids: Vec<Uuid> = deltas.keys().copied().collect();
    let rows = sqlx::query(
        "SELECT id, kind::text AS kind, currency::text AS currency
         FROM accounts WHERE id = ANY($1) ORDER BY id FOR UPDATE",
    )
    .bind(&ids)
    .fetch_all(&mut **tx)
    .await?;
    if rows.len() != ids.len() {
        return Err(AppError::NotFound("account".into()));
    }

    for row in &rows {
        let id: Uuid = row.get("id");
        let currency: &str = row.get("currency");
        if currency != p.currency {
            return Err(AppError::Invalid(format!(
                "account {id} is held in {currency}, but this transaction is in {}",
                p.currency
            )));
        }
    }

    for row in &rows {
        let kind: &str = row.get("kind");
        let id: Uuid = row.get("id");
        let delta = deltas[&id];
        if kind != "user_wallet" || delta >= 0 {
            continue;
        }
        let balance = balance_of(tx, id).await?;
        if balance + delta < 0 {
            return Err(AppError::InsufficientFunds(format!(
                "{} {}",
                format_minor(balance),
                p.currency
            )));
        }
    }

    let amounts: Vec<i64> = ids.iter().map(|id| deltas[id]).collect();
    sqlx::query(
        "INSERT INTO ledger_entries (transaction_id, account_id, amount_minor)
         SELECT $1, id, amount FROM unnest($2::uuid[], $3::bigint[]) AS leg(id, amount)",
    )
    .bind(txn_id)
    .bind(&ids)
    .bind(&amounts)
    .execute(&mut **tx)
    .await?;

    Ok(PostOutcome::Created(txn_id))
}

async fn replay(
    tx: &mut Transaction<'_, Postgres>,
    created_by: Option<Uuid>,
    idempotency_key: Option<&str>,
    stripe_event_id: Option<&str>,
    fingerprint: Option<&str>,
) -> AppResult<PostOutcome> {
    let row = if let Some(key) = idempotency_key {
        // Keys are scoped to their sender, which is also what the unique index
        // enforces; a shared table must not let two people share a key space.
        sqlx::query(
            "SELECT id, request_fingerprint FROM ledger_transactions
             WHERE idempotency_key = $1 AND created_by IS NOT DISTINCT FROM $2",
        )
        .bind(key)
        .bind(created_by)
        .fetch_optional(&mut **tx)
        .await?
    } else if let Some(event) = stripe_event_id {
        sqlx::query(
            "SELECT id, request_fingerprint FROM ledger_transactions WHERE stripe_event_id = $1",
        )
        .bind(event)
        .fetch_optional(&mut **tx)
        .await?
    } else {
        None
    };

    let Some(row) = row else {
        return Err(AppError::Internal(
            "unique violation without a key to look up".into(),
        ));
    };
    let id: Uuid = row.get("id");
    let stored: Option<String> = row.get("request_fingerprint");
    if let (Some(stored), Some(given)) = (stored, fingerprint)
        && stored != given
    {
        return Err(AppError::IdempotencyConflict);
    }
    Ok(PostOutcome::Replayed(id))
}

pub async fn balance_of(
    tx: &mut Transaction<'_, Postgres>,
    account_id: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COALESCE(sum(amount_minor), 0)::bigint FROM ledger_entries WHERE account_id = $1",
    )
    .bind(account_id)
    .fetch_one(&mut **tx)
    .await
}

pub async fn balance(db: &PgPool, account_id: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COALESCE(sum(amount_minor), 0)::bigint FROM ledger_entries WHERE account_id = $1",
    )
    .bind(account_id)
    .fetch_one(db)
    .await
}

/// "1250" -> "12.50". Display only; never feed this back into arithmetic.
pub fn format_minor(amount_minor: i64) -> String {
    let sign = if amount_minor < 0 { "-" } else { "" };
    let abs = amount_minor.unsigned_abs();
    format!("{}{}.{:02}", sign, abs / 100, abs % 100)
}

pub fn fingerprint(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(parts.join("\u{1f}").as_bytes());
    hex::encode(hasher.finalize())
}
