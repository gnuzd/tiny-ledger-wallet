// nexxo-fp: 2c6fc14b
use std::collections::HashMap;

use axum::{
    Json,
    extract::{Query, State},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row;
use uuid::Uuid;

use crate::{auth::CurrentUser, error::AppError, error::AppResult, state::AppState};

#[derive(Deserialize)]
pub struct Browse {
    kind: Option<String>,
    limit: Option<i64>,
}

/// Demo-only ledger browser: every transaction with both legs side by side, so
/// the zero-sum rule is visible instead of claimed. Gated by `LEDGER_VIEW`, and
/// the gate defaults off, so a real deployment must opt in.
pub async fn all(
    State(state): State<AppState>,
    _user: CurrentUser,
    Query(q): Query<Browse>,
) -> AppResult<Json<Value>> {
    if !state.cfg.ledger_view {
        return Err(AppError::NotFound("ledger browser".into()));
    }

    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let rows = sqlx::query(
        "SELECT id, kind::text AS kind, memo, created_at
         FROM ledger_transactions
         WHERE $1::text IS NULL OR kind::text = $1
         ORDER BY created_at DESC, id DESC
         LIMIT $2",
    )
    .bind(&q.kind)
    .bind(limit)
    .fetch_all(&state.db)
    .await?;

    let ids: Vec<Uuid> = rows.iter().map(|r| r.get("id")).collect();
    let legs = sqlx::query(
        "SELECT e.transaction_id, e.amount_minor,
                coalesce(u.handle, a.kind::text) AS account
         FROM ledger_entries e
         JOIN accounts a ON a.id = e.account_id
         LEFT JOIN users u ON u.id = a.user_id
         WHERE e.transaction_id = ANY($1)
         ORDER BY e.amount_minor DESC",
    )
    .bind(&ids)
    .fetch_all(&state.db)
    .await?;

    let mut by_txn: HashMap<Uuid, Vec<Value>> = HashMap::new();
    for leg in &legs {
        let txn: Uuid = leg.get("transaction_id");
        by_txn.entry(txn).or_default().push(json!({
            "account": leg.get::<String, _>("account"),
            "amount_minor": leg.get::<i64, _>("amount_minor"),
        }));
    }

    let items: Vec<Value> = rows
        .iter()
        .map(|row| {
            let id: Uuid = row.get("id");
            let entries = by_txn.remove(&id).unwrap_or_default();
            let sum: i64 = entries
                .iter()
                .filter_map(|e| e.get("amount_minor").and_then(Value::as_i64))
                .sum();
            json!({
                "id": id,
                "kind": row.get::<String, _>("kind"),
                "memo": row.get::<String, _>("memo"),
                "created_at": row.get::<chrono::DateTime<chrono::Utc>, _>("created_at"),
                "entries": entries,
                "sum_minor": sum,
            })
        })
        .collect();

    Ok(Json(json!({ "items": items })))
}
