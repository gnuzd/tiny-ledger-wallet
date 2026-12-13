// nexxo-fp: 4cfde0fc
use std::{convert::Infallible, time::Duration};

use axum::{
    extract::State,
    response::sse::{Event, KeepAlive, Sse},
};
use futures_util::stream::{self, Stream};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{auth::CurrentUser, state::AppState};

/// Pushes "something moved in your wallet" when a new ledger entry lands, so an
/// open wallet updates while the payer is still on the payment page.
///
/// shortcut: one indexed query per open stream per second. That is fine for one
/// process and a few hundred users; upgrade to LISTEN/NOTIFY when the poll shows
/// up in the database metrics.
pub async fn stream(
    State(state): State<AppState>,
    user: CurrentUser,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let cursor = latest_seq(&state.db, user.id).await.unwrap_or(0);

    let stream = stream::unfold(cursor, move |cursor| {
        let state = state.clone();
        let user_id = user.id;
        async move {
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                match latest_seq(&state.db, user_id).await {
                    Ok(seq) if seq > cursor => {
                        let data = json!({ "seq": seq }).to_string();
                        let event = Event::default().event("entry").data(data);
                        return Some((Ok(event), seq));
                    }
                    Ok(_) => continue,
                    Err(e) => {
                        tracing::warn!(error = %e, "live feed poll failed");
                        continue;
                    }
                }
            }
        }
    });

    Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
}

/// Highest entry sequence in this user's wallet, or 0 for a new wallet.
async fn latest_seq(db: &PgPool, user_id: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT coalesce(max(e.seq), 0)
         FROM ledger_entries e
         JOIN accounts a ON a.id = e.account_id
         WHERE a.user_id = $1",
    )
    .bind(user_id)
    .fetch_one(db)
    .await
}
