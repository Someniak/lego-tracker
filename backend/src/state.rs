/** Application state: the SQLite pool + cookie-session configuration.
 *
 * One `AppState` is cloned into every handler (it is `Arc`-backed internally),
 * so nothing reaches for a global.
 */
use std::sync::Arc;

use std::str::FromStr;

use axum_extra::extract::cookie::SameSite;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;

use crate::error::ServiceError;
use crate::images;
use crate::integrations::bricklink_api::BrickLink;
use crate::integrations::part_csv as partcatalog;
use crate::integrations::Registry;

#[derive(Clone)]
pub struct AppState {
    pub db: SqlitePool,
    pub config: Arc<Config>,
    /// Keyed API providers with keyless public fallbacks, running through one
    /// registry. A fresh install with no keys still uses the public routes.
    pub providers: Registry,
    /// Where set and part pictures come from. Keyless CDNs.
    pub images: images::Sources,
    /// Keyless part-name CSV fallback, used when no keyed part provider answers.
    pub partcatalog: partcatalog::Source,
    /// The optional BrickLink API client. Carries credentials, so it never
    /// derives `Debug`. Kept for the inventory detail its Store API alone has;
    /// catalog facts and prices do not depend on it.
    pub bricklink: BrickLink,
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
