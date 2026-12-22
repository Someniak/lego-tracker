/** Application state: the SQLite pool + cookie-session configuration.
 *
 * One `AppState` is cloned into every handler (it is `Arc`-backed internally),
 * so nothing reaches for a global.
 */
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use axum_extra::extract::cookie::SameSite;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

use crate::error::{ApiResult, ServiceError};
use crate::images;
use crate::integrations::Registry;
use crate::models::OwnerId;

#[derive(Clone)]
pub struct AppState {
    pub db: SqlitePool,
    pub config: Arc<Config>,
    /// Keyed API providers with keyless public fallbacks, running through one
    /// registry. A fresh install with no keys still uses the public routes.
    pub providers: Registry,
    /// Where set pictures come from. Keyless CDNs.
    pub images: images::Sources,
    /// Single-flight locks for cacheable external lookups, so two concurrent
    /// requests for the same cold key do not both hit the upstream.
    pub key_locks: KeyedLocks,
    /// One full price rescan per owner at a time.
    pub rescans: RescanGuard,
    /// Per-email throttle for failed login attempts.
    pub login_limiter: LoginLimiter,
}

/// A fixed set of striped async locks keyed by a string.
///
/// The stripes are hashed rather than mapped one-to-one to avoid an unbounded
/// map of dead keys. A hash collision only serialises two unrelated lookups; it
/// can never deadlock because handlers acquire one stripe at a time.
#[derive(Clone)]
pub struct KeyedLocks {
    stripes: Arc<Vec<tokio::sync::Mutex<()>>>,
}

impl Default for KeyedLocks {
    fn default() -> Self {
        Self {
            stripes: Arc::new((0..64).map(|_| tokio::sync::Mutex::new(())).collect()),
        }
    }
}

impl KeyedLocks {
    pub async fn lock(&self, key: &str) -> tokio::sync::MutexGuard<'_, ()> {
        let mut hasher = DefaultHasher::new();
        key.hash(&mut hasher);
        let index = (hasher.finish() as usize) % self.stripes.len();
        self.stripes[index].lock().await
    }
}

/// One price source's in-flight and cumulative activity during a full rescan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveSource {
    pub id: &'static str,
    pub label: &'static str,
    /// How many set lookups are querying this source right now.
    pub active: usize,
    /// How many set-source lookups have been started in this run.
    pub queried: usize,
}

/// One set currently in flight during a full rescan, with its display title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveSet {
    pub set_number: String,
    pub name: String,
}

/// Snapshot of one owner's full rescan: how far it is and how its finished sets
/// were classified, plus the sets/sources currently in flight.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RescanProgress {
    pub total: i64,
    pub completed: i64,
    pub refreshed: i64,
    pub unpriced: i64,
    pub failed: i64,
    /// First active set's number in launch order, kept for compatibility.
    pub current_set: Option<String>,
    /// Every set currently being looked up, in launch order, with its title.
    pub active_sets: Vec<ActiveSet>,
    /// Sources queried in this run so far, with how many are active now.
    pub sources: Vec<ActiveSource>,
}

/// How one finished set in a full rescan is counted toward progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RescanOutcome {
    Refreshed,
    Unpriced,
    Failed,
}

/// Tracks which owners currently have a full rescan in flight, and its progress.
#[derive(Clone, Default)]
pub struct RescanGuard {
    active: Arc<Mutex<HashMap<OwnerId, RescanProgress>>>,
}

impl RescanGuard {
    /// Reserve the owner's rescan slot. `None` means one is already running.
    pub fn try_start(&self, owner_id: OwnerId) -> Option<RescanPermit> {
        let mut active = self
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if active.contains_key(&owner_id) {
            return None;
        }
        active.insert(owner_id, RescanProgress::default());
        Some(RescanPermit {
            guard: self.clone(),
            owner_id,
            tracker: RescanTracker {
                guard: self.clone(),
                owner_id,
            },
        })
    }

    /// The owner's in-flight rescan progress, or `None` when none is running.
    pub fn progress(&self, owner_id: OwnerId) -> Option<RescanProgress> {
        let active = self
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        active.get(&owner_id).cloned()
    }
}

/// Cloneable progress handle carried into concurrent rescan tasks.
///
/// Unlike [`RescanPermit`], dropping a tracker never releases the owner's slot;
/// the permit owns that lifetime.
#[derive(Clone)]
pub struct RescanTracker {
    guard: RescanGuard,
    owner_id: OwnerId,
}

impl RescanTracker {
    /// Record how many owned sets the run will walk.
    pub fn set_total(&self, total: i64) {
        self.update(|progress| progress.total = total);
    }

    /// Mark a set — with its title — as in flight.
    pub fn begin_set(&self, set_number: &str, name: &str) {
        self.update(|progress| {
            if !progress
                .active_sets
                .iter()
                .any(|seen| seen.set_number == set_number)
            {
                progress.active_sets.push(ActiveSet {
                    set_number: set_number.to_string(),
                    name: name.to_string(),
                });
            }
            progress.current_set = progress
                .active_sets
                .first()
                .map(|seen| seen.set_number.clone());
        });
    }

    /// Count one finished set and remove it from the in-flight list.
    pub fn finish_set(&self, set_number: &str, outcome: RescanOutcome) {
        self.update(|progress| {
            progress
                .active_sets
                .retain(|seen| seen.set_number != set_number);
            progress.current_set = progress
                .active_sets
                .first()
                .map(|seen| seen.set_number.clone());
            progress.completed += 1;
            match outcome {
                RescanOutcome::Refreshed => progress.refreshed += 1,
                RescanOutcome::Unpriced => progress.unpriced += 1,
                RescanOutcome::Failed => progress.failed += 1,
            }
        });
    }

    /// Mark one source lookup as active until the returned guard drops.
    pub fn enter_source(&self, id: &'static str, label: &'static str) -> ActiveSourceGuard {
        self.update(|progress| {
            if let Some(source) = progress.sources.iter_mut().find(|seen| seen.id == id) {
                source.active += 1;
                source.queried += 1;
            } else {
                progress.sources.push(ActiveSource {
                    id,
                    label,
                    active: 1,
                    queried: 1,
                });
            }
        });
        ActiveSourceGuard {
            tracker: self.clone(),
            id,
        }
    }

    fn leave_source(&self, id: &'static str) {
        self.update(|progress| {
            if let Some(source) = progress.sources.iter_mut().find(|seen| seen.id == id) {
                source.active = source.active.saturating_sub(1);
            }
        });
    }

    fn update(&self, change: impl FnOnce(&mut RescanProgress)) {
        let mut active = self
            .guard
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(progress) = active.get_mut(&self.owner_id) {
            change(progress);
        }
    }
}

/// Marks one source lookup active and decrements it on every exit path.
pub struct ActiveSourceGuard {
    tracker: RescanTracker,
    id: &'static str,
}

impl Drop for ActiveSourceGuard {
    fn drop(&mut self) {
        self.tracker.leave_source(self.id);
    }
}

/// Releasing the permit also removes its progress, including on early return or panic.
#[must_use = "dropping the permit immediately releases the rescan slot"]
pub struct RescanPermit {
    guard: RescanGuard,
    owner_id: OwnerId,
    tracker: RescanTracker,
}

impl RescanPermit {
    /// Cloneable progress handle for tasks doing the rescan's work.
    pub fn tracker(&self) -> RescanTracker {
        self.tracker.clone()
    }

    /// Record how many owned sets the run will walk.
    pub fn set_total(&self, total: i64) {
        self.tracker.set_total(total);
    }

    /// Mark a set — with its title — as in flight.
    pub fn begin_set(&self, set_number: &str, name: &str) {
        self.tracker.begin_set(set_number, name);
    }

    /// Count one finished set and remove it from the in-flight list.
    pub fn finish_set(&self, set_number: &str, outcome: RescanOutcome) {
        self.tracker.finish_set(set_number, outcome);
    }
}

impl Drop for RescanPermit {
    fn drop(&mut self) {
        let mut active = self
            .guard
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        active.remove(&self.owner_id);
    }
}

const LOGIN_MAX_FAILURES: usize = 5;
const LOGIN_WINDOW: Duration = Duration::from_secs(5 * 60);
const LOGIN_MAX_KEYS: usize = 1024;

/// Sliding-window-ish throttle for failed logins, keyed by normalised email.
///
/// Only failures are counted, so a valid login clears the counter. Kept in
/// memory: a restart clears lockouts, which is preferable to a persisted table
/// for a single-user tracker. Keys are fixed-size SHA-256 digests rather than
/// the raw email, so even a future caller passing an oversized string cannot
/// grow the map by more than a constant per entry.
#[derive(Clone, Default)]
pub struct LoginLimiter {
    attempts: Arc<Mutex<HashMap<[u8; 32], Attempts>>>,
}

struct Attempts {
    failures: usize,
    in_flight: usize,
    first_at: Instant,
}

/// One admitted credential check. Admission reserves a slot atomically with the
/// check so concurrent bursts cannot all pass `begin` before failures land.
///
/// Call [`LoginAttempt::succeeded`] on a valid login or
/// [`LoginAttempt::failed`] on a credential mismatch. Dropping the guard without
/// settling releases the reservation without consuming the quota, keeping
/// database or validation errors out of the failure count.
pub struct LoginAttempt {
    limiter: LoginLimiter,
    key: [u8; 32],
    settled: bool,
}

impl LoginLimiter {
    /// Reserve an attempt before hashing if this address has quota left.
    pub fn begin(&self, email: &str) -> ApiResult<LoginAttempt> {
        let now = Instant::now();
        let key = login_key(email);
        let mut attempts = self
            .attempts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        prune_expired(&mut attempts, now);
        if attempts
            .get(&key)
            .is_some_and(|entry| entry.failures + entry.in_flight >= LOGIN_MAX_FAILURES)
        {
            return Err(too_many_attempts());
        }
        if !attempts.contains_key(&key) && attempts.len() >= LOGIN_MAX_KEYS {
            evict_oldest(&mut attempts);
        }
        let entry = attempts.entry(key).or_insert(Attempts {
            failures: 0,
            in_flight: 0,
            first_at: now,
        });
        entry.in_flight += 1;
        Ok(LoginAttempt {
            limiter: self.clone(),
            key,
            settled: false,
        })
    }

    fn settle_success(&self, key: [u8; 32]) {
        let now = Instant::now();
        let mut attempts = self
            .attempts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(entry) = attempts.get_mut(&key) {
            entry.in_flight = entry.in_flight.saturating_sub(1);
            entry.failures = 0;
            if entry.in_flight == 0 {
                attempts.remove(&key);
            } else {
                entry.first_at = now;
            }
        }
    }

    fn settle_failure(&self, key: [u8; 32]) {
        let now = Instant::now();
        let mut attempts = self
            .attempts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let entry = attempts.entry(key).or_insert(Attempts {
            failures: 0,
            in_flight: 0,
            first_at: now,
        });
        entry.in_flight = entry.in_flight.saturating_sub(1);
        entry.failures += 1;
    }

    fn release(&self, key: [u8; 32]) {
        let mut attempts = self
            .attempts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(entry) = attempts.get_mut(&key) {
            entry.in_flight = entry.in_flight.saturating_sub(1);
            if entry.failures == 0 && entry.in_flight == 0 {
                attempts.remove(&key);
            }
        }
    }
}

impl LoginAttempt {
    /// The credential check passed: clear the failure window for this address.
    pub fn succeeded(mut self) {
        self.settled = true;
        self.limiter.settle_success(self.key);
    }

    /// The credential check failed: keep the slot counted in the window.
    pub fn failed(mut self) {
        self.settled = true;
        self.limiter.settle_failure(self.key);
    }
}

impl Drop for LoginAttempt {
    fn drop(&mut self) {
        if !self.settled {
            self.limiter.release(self.key);
        }
    }
}

fn login_key(email: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(email.as_bytes());
    hasher.finalize().into()
}

fn too_many_attempts() -> ServiceError {
    ServiceError::domain(
        "too_many_attempts",
        "Too many failed sign-in attempts. Try again shortly.",
        StatusCode::TOO_MANY_REQUESTS,
    )
}

fn prune_expired(attempts: &mut HashMap<[u8; 32], Attempts>, now: Instant) {
    // `retain` drops expired entries in place instead of cloning every key out
    // first, so pruning cannot spike memory on a full map.
    attempts.retain(|_, entry| now.duration_since(entry.first_at) < LOGIN_WINDOW);
}

fn evict_oldest(attempts: &mut HashMap<[u8; 32], Attempts>) {
    if let Some(oldest) = attempts
        .iter()
        .min_by_key(|(_, entry)| entry.first_at)
        .map(|(key, _)| *key)
    {
        attempts.remove(&oldest);
    }
}

pub struct Config {
    /// Name of the session cookie.
    pub cookie_name: String,
    /// `Secure` on the cookie. Off in dev (plain HTTP on localhost), on in prod.
    pub cookie_secure: bool,
    pub cookie_same_site: SameSite,
    /// Session lifetime in seconds.
    pub session_ttl_secs: i64,
    /// Directory holding the built SPA (`index.html` + `assets/`).
    pub static_dir: String,
}

impl Config {
    /// Reads the environment with dev-safe defaults, so `cargo run` works with
    /// no setup at all.
    pub fn from_env() -> Self {
        let secure = std::env::var("COOKIE_SECURE")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        Self {
            cookie_name: std::env::var("SESSION_COOKIE_NAME")
                .unwrap_or_else(|_| "lego_session".into()),
            cookie_secure: secure,
            cookie_same_site: SameSite::Lax,
            // 30 days: a collection tracker is not a bank; being logged out
            // mid-inventory-edit is the worse failure.
            session_ttl_secs: std::env::var("SESSION_TTL_SECS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(60 * 60 * 24 * 30),
            static_dir: std::env::var("STATIC_DIR").unwrap_or_else(|_| "../frontend/dist".into()),
        }
    }
}

/// Open (and create on first run) the SQLite database, then apply the embedded
/// migrations. SQLite needs a few pragmas to behave under concurrent requests.
pub async fn connect(database_url: &str) -> Result<SqlitePool, ServiceError> {
    let options = SqliteConnectOptions::from_str(database_url)
        .map_err(|err| {
            tracing::error!(error = %err, "invalid DATABASE_URL");
            ServiceError::Internal("Invalid database configuration.".into())
        })?
        .create_if_missing(true)
        // WAL lets readers run while a writer holds the lock — the SPA polls
        // several endpoints at once.
        .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
        // Wait rather than fail when two writes collide.
        .busy_timeout(std::time::Duration::from_secs(5))
        .foreign_keys(true)
        .synchronous(sqlx::sqlite::SqliteSynchronous::Normal);

    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(options)
        .await?;

    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "migrations failed");
            ServiceError::Internal("Could not prepare the database.".into())
        })?;

    Ok(pool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limiter_bound_holds_under_many_live_keys() {
        let limiter = LoginLimiter::default();
        for index in 0..(LOGIN_MAX_KEYS + 200) {
            let attempt = limiter
                .begin(&format!("user{index}@example.com"))
                .expect("quota available");
            attempt.failed();
        }
        let attempts = limiter
            .attempts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(attempts.len(), LOGIN_MAX_KEYS);
        assert!(attempts.keys().all(|key| key.len() == 32));
    }

    #[test]
    fn oversized_email_is_bounded_to_one_fixed_size_key() {
        let limiter = LoginLimiter::default();
        let huge = "z".repeat(1_500_000);
        let attempt = limiter.begin(&huge).expect("first attempt admitted");
        attempt.failed();
        let attempts = limiter
            .attempts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(attempts.len(), 1);
        assert!(attempts.keys().all(|key| key.len() == 32));
    }

    #[test]
    fn concurrent_attempts_reserve_slots_before_the_kdf_runs() {
        let limiter = LoginLimiter::default();
        let admitted: Vec<LoginAttempt> = (0..LOGIN_MAX_FAILURES)
            .map(|_| limiter.begin("owner@example.com").expect("slot available"))
            .collect();
        let Err(err) = limiter.begin("owner@example.com") else {
            panic!("sixth in-flight attempt must be refused");
        };
        assert_eq!(err.code(), "too_many_attempts");
        for attempt in admitted {
            attempt.failed();
        }
        let Err(err) = limiter.begin("owner@example.com") else {
            panic!("five recorded failures must keep the window closed");
        };
        assert_eq!(err.code(), "too_many_attempts");
    }

    #[test]
    fn non_credential_error_releases_reservation_without_counting() {
        let limiter = LoginLimiter::default();
        let attempt = limiter.begin("owner@example.com").expect("slot available");
        drop(attempt);
        let attempt = limiter.begin("owner@example.com").expect("slot released");
        attempt.succeeded();
        let attempts = limiter
            .attempts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        assert!(attempts.is_empty());
    }
}
