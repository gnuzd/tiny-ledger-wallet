// nexxo-fp: 5f641418
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use sqlx::PgPool;
use uuid::Uuid;
use webauthn_rs::prelude::{PasskeyAuthentication, PasskeyRegistration, Webauthn};

use crate::config::Config;

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub cfg: Arc<Config>,
    pub http: reqwest::Client,
    pub webauthn: Arc<Webauthn>,
    pub limits: RateLimiter,
    pub challenges: ChallengeStore,
}

/// Sliding-window limiter, enough for one process. A second instance would need
/// a shared store; the deployment runs one.
#[derive(Clone, Default)]
pub struct RateLimiter {
    hits: Arc<Mutex<HashMap<String, Vec<Instant>>>>,
}

impl RateLimiter {
    /// Records a hit and reports whether it stayed under `max` in `window`.
    pub fn allow(&self, key: &str, max: usize, window: Duration) -> bool {
        let now = Instant::now();
        let mut hits = self.hits.lock().expect("rate limiter lock");
        let entry = hits.entry(key.to_string()).or_default();
        entry.retain(|t| now.duration_since(*t) < window);
        entry.push(now);
        entry.len() <= max
    }
}

/// The half-finished WebAuthn ceremony a challenge belongs to.
pub enum ChallengeState {
    Register(PasskeyRegistration),
    Login(PasskeyAuthentication),
}

/// WebAuthn challenge state between `begin` and `finish`. In memory on purpose:
/// a challenge lives for minutes, a restart simply makes the user retry, and
/// keeping the typed state means no serialisation of secrets.
type Challenge = (ChallengeKind, ChallengeState, Instant);

#[derive(Clone, Default)]
pub struct ChallengeStore {
    inner: Arc<Mutex<HashMap<Uuid, Challenge>>>,
}

#[derive(Clone, Copy)]
pub enum ChallengeKind {
    Register(Uuid),
    Login(Uuid),
}

impl ChallengeStore {
    pub fn put(&self, kind: ChallengeKind, state: ChallengeState) -> Uuid {
        let id = Uuid::new_v4();
        let mut map = self.inner.lock().expect("challenge lock");
        map.retain(|_, (_, _, created)| created.elapsed() < Duration::from_secs(300));
        map.insert(id, (kind, state, Instant::now()));
        id
    }

    /// Challenges are single use.
    pub fn take(&self, id: Uuid) -> Option<(ChallengeKind, ChallengeState)> {
        let mut map = self.inner.lock().expect("challenge lock");
        let (kind, state, created) = map.remove(&id)?;
        (created.elapsed() < Duration::from_secs(300)).then_some((kind, state))
    }
}
