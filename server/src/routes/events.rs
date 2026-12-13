// nexxo-fp: 4cfde0fc
use std::{convert::Infallible, pin::Pin, time::Duration};

use axum::{
    extract::{Query, State},
    response::sse::{Event, KeepAlive, KeepAliveStream, Sse},
};
use futures_util::StreamExt;
use futures_util::stream::{self, Stream};
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{auth::CurrentUser, error::AppError, state::AppState};

type Feed = Pin<Box<dyn Stream<Item = Result<Event, Infallible>> + Send>>;

#[derive(Deserialize)]
pub struct Scope {
    scope: Option<String>,
}

#[derive(Clone, Copy)]
enum Watch {
    User(Uuid),
    All,
}

/// Pushes "something moved in your wallet" when a new ledger entry lands, so an
/// open wallet updates while the payer is still on the payment page.
///
/// shortcut: one indexed query per open stream per second. That is fine for one
/// process and a few hundred users; upgrade to LISTEN/NOTIFY when the poll shows
/// up in the database metrics.
pub async fn stream(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<Scope>,
) -> Result<Sse<KeepAliveStream<Feed>>, AppError> {
    let watch = match q.scope.as_deref().unwrap_or("user") {
        "user" => Watch::User(user.id),
        // The global feed exists only where the ledger browser does.
        "all" if state.cfg.ledger_view => Watch::All,
        "all" => return Err(AppError::NotFound("ledger browser".into())),
        _ => return Err(AppError::Invalid("unknown scope".into())),
    };
    let cursor = latest_seq(&state.db, watch).await.unwrap_or(0);

    let stream = stream::unfold(cursor, move |cursor| {
        let state = state.clone();
        async move {
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                match latest_seq(&state.db, watch).await {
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

    // Write a byte straight away: a proxy that buffers until the first chunk
    // otherwise holds the headers back, and the browser never fires `open`.
    let ready = stream::once(async { Ok(Event::default().comment("ready")) });
    let feed: Feed = Box::pin(ready.chain(stream));
    Ok(Sse::new(feed).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))))
}

/// Highest entry sequence this feed cares about, or 0 for an empty one.
async fn latest_seq(db: &PgPool, watch: Watch) -> Result<i64, sqlx::Error> {
    match watch {
        Watch::User(user_id) => {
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
        Watch::All => {
            sqlx::query_scalar("SELECT coalesce(max(seq), 0) FROM ledger_entries")
                .fetch_one(db)
                .await
        }
    }
}
