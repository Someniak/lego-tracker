/** Accounts: register, log in, and the `me` read.
 *
 * Deliberately small — this is a personal collection tracker, not an identity
 * provider. No email verification, no password reset mail: a single-user instance
 * is bootstrapped from the environment (see `bootstrap`), and registration is
 * closed once the first account exists.
 */
use chrono::Utc;
use sqlx::SqlitePool;

use crate::auth::{hash_password, verify_password};
use crate::error::{ApiResult, ServiceError};
use crate::models::{LoginIn, RegisterIn, UserOut};

pub const MIN_PASSWORD_LEN: usize = 8;

/// Run a password KDF off the async runtime.
///
/// Argon2id is deliberately slow and memory-hard: at the crate's default
/// (`m_cost = 19456` KiB, `t_cost = 2`) one verify burns ~100 ms of CPU. Calling
/// it straight from a handler parks a tokio worker thread for that whole time, so
/// a login burst stalls every other request on that worker — a stalled health
/// check included. `spawn_blocking` moves it to the blocking pool, which is what
/// it is for.
///
/// Every KDF call in this module goes through here, including the dummy hash on
/// the unknown-email path. That one is easy to miss: if it stayed inline it would
/// still block a worker, and it would also be the cheaper branch — which would
/// reintroduce the account-enumeration timing difference the dummy hash exists to
/// remove.
async fn offload<T, F>(work: F) -> ApiResult<T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(work).await.map_err(|err| {
        // A `JoinError` here means the closure panicked. Log it and answer
        // generically rather than letting the request hang or the error detail
        // reach the client.
        tracing::error!(error = %err, "password hashing task panicked");
        ServiceError::Internal("Could not process the password.".into())
    })
}

fn normalise_email(email: &str) -> String {
    email.trim().to_lowercase()
}

/// Loose shape check. Rejecting an address the app cannot mail anyway is noise;
/// this only catches an obviously wrong value before it becomes a username.
fn validate_email(email: &str) -> ApiResult<()> {
    let has_at = email.matches('@').count() == 1;
    let (local, domain) = email.split_once('@').unwrap_or(("", ""));
    if !has_at
        || local.is_empty()
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
        || email.contains(char::is_whitespace)
        || email.len() > 254
    {
        return Err(ServiceError::bad_request(
            "invalid_email",
            "That email address does not look right.",
        ));
    }
    Ok(())
}

pub async fn count_users(pool: &SqlitePool) -> ApiResult<i64> {
    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await?;
    Ok(n)
}

/// Register a collector. Open only while the instance has no accounts: after
/// that, a new account would be a second, separate collection on a personal
/// instance, which is not a feature — it is a bug with a form on it.
pub async fn register(pool: &SqlitePool, input: RegisterIn) -> ApiResult<UserOut> {
    let email = normalise_email(&input.email);
    validate_email(&email)?;

    if input.password.len() < MIN_PASSWORD_LEN {
        return Err(ServiceError::bad_request(
            "weak_password",
            format!("Use at least {MIN_PASSWORD_LEN} characters."),
        ));
    }

    if count_users(pool).await? > 0 {
        return Err(ServiceError::Forbidden(
            "Registration is closed on this instance.".into(),
        ));
    }

    let name = input.name.trim();
    let name = if name.is_empty() {
        email.clone()
    } else {
        name.to_string()
    };

    let password = input.password;
    let hash = offload(move || hash_password(&password)).await??;
    let now = Utc::now().to_rfc3339();
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO users (email, name, password_hash, created_at)
         VALUES (?, ?, ?, ?)
         RETURNING id",
    )
    .bind(&email)
    .bind(&name)
    .bind(&hash)
    .bind(&now)
    .fetch_one(pool)
    .await?;

    Ok(UserOut { id, email, name })
}

/// Verify credentials and hand back the user. The single error for both "no such
/// email" and "wrong password" is intentional: distinguishing them tells an
/// unauthenticated caller which addresses exist.
pub async fn authenticate(pool: &SqlitePool, input: LoginIn) -> ApiResult<UserOut> {
    let email = normalise_email(&input.email);
    let row: Option<(i64, String, String, String)> =
        sqlx::query_as("SELECT id, email, name, password_hash FROM users WHERE email = ?")
            .bind(&email)
            .fetch_optional(pool)
            .await?;

    let Some((id, email, name, hash)) = row else {
        // Still run a verification against a dummy hash so a missing account and
        // a wrong password take comparable time. Offloaded like the real one, or
        // this branch would be the fast one and leak which addresses exist.
        let password = input.password;
        offload(move || verify_password(&password, dummy_hash())).await?;
        return Err(ServiceError::Unauthorized(
            "That email and password do not match.".into(),
        ));
    };

    let password = input.password;
    let verified = offload(move || verify_password(&password, &hash)).await?;
    if !verified {
        return Err(ServiceError::Unauthorized(
            "That email and password do not match.".into(),
        ));
    }

    Ok(UserOut { id, email, name })
}

/// A hash of a fixed string, used only to spend the same time when the account
/// does not exist. Computed at first use rather than written as a literal: a
/// hand-typed Argon2 string is easy to get subtly wrong, and a malformed one
/// would make the timing equaliser fail open (it returns false instantly).
fn dummy_hash() -> &'static str {
    static DUMMY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    DUMMY.get_or_init(|| {
        hash_password("dummy-password-for-timing")
            .unwrap_or_else(|_| String::from("$argon2id$v=19$m=19456,t=2,p=1$c2FsdHNhbHQ$aGFzaA"))
    })
}

/// Create the first account from the environment when the database is empty.
///
/// Lets a fresh container come up usable without a sign-up round trip:
/// `BOOTSTRAP_EMAIL` + `BOOTSTRAP_PASSWORD`. A no-op once any user exists, so a
/// restart never resurrects a deleted account or resets a changed password.
pub async fn bootstrap(pool: &SqlitePool) -> ApiResult<()> {
    let (Ok(email), Ok(password)) = (
        std::env::var("BOOTSTRAP_EMAIL"),
        std::env::var("BOOTSTRAP_PASSWORD"),
    ) else {
        return Ok(());
    };
    if email.trim().is_empty() || password.is_empty() {
        return Ok(());
    }
    if count_users(pool).await? > 0 {
        return Ok(());
    }
    let name = std::env::var("BOOTSTRAP_NAME").unwrap_or_else(|_| "Collector".into());
    let created = register(
        pool,
        RegisterIn {
            email,
            name,
            password,
        },
    )
    .await?;
    tracing::info!(email = %created.email, "bootstrapped the first account");
    Ok(())
}
