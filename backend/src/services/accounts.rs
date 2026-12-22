/** Accounts: register, log in, and the `me` read.
 *
 * Deliberately small — this is a personal collection tracker, not an identity
 * provider. No email verification, no password reset mail: a single-user instance
 * is bootstrapped from the environment (see `bootstrap`), and registration is
 * closed once the first account exists.
 */
use axum::http::StatusCode;
use chrono::Utc;
use sqlx::SqlitePool;

use crate::auth::{hash_password, verify_password};
use crate::error::{ApiResult, ServiceError};
use crate::models::{ChangePasswordIn, LoginIn, RegisterIn, UserOut};
use crate::repositories::accounts as repo;

pub const MIN_PASSWORD_LEN: usize = 8;
pub const MAX_PASSWORD_LEN: usize = 128;

/// The value shipped in `prd.env.example`. Copying the example must fail
/// clearly instead of creating an account with a publicly known password.
pub const BOOTSTRAP_PLACEHOLDER_PASSWORD: &str = "change-me-to-something-long-and-random";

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

/// Canonical email key used for storage, authentication and the login throttle.
pub fn normalise_email(email: &str) -> String {
    email.trim().to_lowercase()
}

/// Cap the password before it reaches Argon2. Without a maximum, an
/// authenticated-free endpoint could be asked to hash megabytes of input.
/// Both bounds count Unicode characters rather than bytes so a password of
/// multi-byte characters is not judged by its encoded size.
fn validate_password(password: &str) -> ApiResult<()> {
    let length = password.chars().count();
    if length > MAX_PASSWORD_LEN {
        return Err(ServiceError::bad_request(
            "password_too_long",
            format!("Use at most {MAX_PASSWORD_LEN} characters."),
        ));
    }
    if length < MIN_PASSWORD_LEN {
        return Err(ServiceError::bad_request(
            "weak_password",
            format!("Use at least {MIN_PASSWORD_LEN} characters."),
        ));
    }
    Ok(())
}

fn registration_closed() -> ServiceError {
    ServiceError::Forbidden("Registration is closed on this instance.".into())
}

/// Loose shape check. Rejecting an address the app cannot mail anyway is noise;
/// this only catches an obviously wrong value before it becomes a username.
/// Shared by registration and login so an unauthenticated caller cannot send a
/// megabyte-sized address into the login throttle.
pub fn validate_email(email: &str) -> ApiResult<()> {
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
    repo::count_users(pool).await
}

/// Register a collector. Open only while the instance has no accounts: after
/// that, a new account would be a second, separate collection on a personal
/// instance, which is not a feature — it is a bug with a form on it.
pub async fn register(pool: &SqlitePool, input: RegisterIn) -> ApiResult<UserOut> {
    let email = normalise_email(&input.email);
    validate_email(&email)?;
    validate_password(&input.password)?;

    if count_users(pool).await? > 0 {
        return Err(registration_closed());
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
    let Some(id) = repo::insert_first_user(pool, &email, &name, &hash, &now).await? else {
        return Err(registration_closed());
    };

    Ok(UserOut { id, email, name })
}

/// Verify credentials and hand back the user. The single error for both "no such
/// email" and "wrong password" is intentional: distinguishing them tells an
/// unauthenticated caller which addresses exist.
pub async fn authenticate(pool: &SqlitePool, input: LoginIn) -> ApiResult<UserOut> {
    let email = normalise_email(&input.email);
    validate_email(&email)?;
    validate_password(&input.password)?;
    let Some(user) = repo::find_auth_user(pool, &email).await? else {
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
    let hash = user.password_hash;
    let verified = offload(move || verify_password(&password, &hash)).await?;
    if !verified {
        return Err(ServiceError::Unauthorized(
            "That email and password do not match.".into(),
        ));
    }

    Ok(UserOut {
        id: user.id,
        email: user.email,
        name: user.name,
    })
}

/// Change an authenticated account's password after re-verifying the current
/// one. The new password obeys the same policy as registration, must differ
/// from the current one, and the update revokes every existing session in the
/// same transaction as the hash change.
pub async fn change_password(
    pool: &SqlitePool,
    user_id: i64,
    input: ChangePasswordIn,
) -> ApiResult<()> {
    validate_password(&input.new_password)?;
    let Some(user) = repo::find_auth_user_by_id(pool, user_id).await? else {
        return Err(ServiceError::Unauthorized("Please log in.".into()));
    };

    let current_password = input.current_password;
    let hash = user.password_hash;
    let candidate = current_password.clone();
    let verified = offload(move || verify_password(&candidate, &hash)).await?;
    if !verified {
        // A domain 401 (not `Unauthorized`) keeps the SPA from treating a
        // mistyped current password as an expired session.
        return Err(ServiceError::domain(
            "invalid_current_password",
            "That current password does not match.",
            StatusCode::UNAUTHORIZED,
        ));
    }
    if input.new_password == current_password {
        return Err(ServiceError::bad_request(
            "password_reused",
            "Choose a password different from your current one.",
        ));
    }

    let new_password = input.new_password;
    let new_hash = offload(move || hash_password(&new_password)).await??;
    repo::update_password_and_revoke_sessions(pool, user_id, &new_hash).await?;
    Ok(())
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

/// The first account to create from `BOOTSTRAP_*` when the database is empty.
#[derive(Debug, Clone)]
pub struct BootstrapCredentials {
    pub email: String,
    pub password: String,
    pub name: String,
}

impl BootstrapCredentials {
    /// Read `BOOTSTRAP_EMAIL` + `BOOTSTRAP_PASSWORD` (+ optional
    /// `BOOTSTRAP_NAME`) from the environment. `None` when bootstrap is not
    /// configured or either required value is empty.
    pub fn from_env() -> Option<Self> {
        let email = std::env::var("BOOTSTRAP_EMAIL").ok()?;
        let password = std::env::var("BOOTSTRAP_PASSWORD").ok()?;
        if email.trim().is_empty() || password.is_empty() {
            return None;
        }
        let name = std::env::var("BOOTSTRAP_NAME").unwrap_or_else(|_| "Collector".into());
        Some(Self {
            email,
            password,
            name,
        })
    }
}

/// Create the first account from explicit credentials when the database is
/// empty.
///
/// Lets a fresh container come up usable without a sign-up round trip. Taking
/// the values as an argument keeps the rule testable without mutating the
/// process environment (which races across parallel test threads). A no-op once
/// any user exists, so a restart never resurrects a deleted account or resets a
/// changed password.
pub async fn bootstrap(
    pool: &SqlitePool,
    credentials: Option<&BootstrapCredentials>,
) -> ApiResult<()> {
    let Some(credentials) = credentials else {
        return Ok(());
    };
    if credentials.email.trim().is_empty() || credentials.password.is_empty() {
        return Ok(());
    }
    if count_users(pool).await? > 0 {
        return Ok(());
    }
    if credentials.password.trim() == BOOTSTRAP_PLACEHOLDER_PASSWORD {
        return Err(ServiceError::bad_request(
            "bootstrap_placeholder_password",
            "BOOTSTRAP_PASSWORD is still the example placeholder. Set a real password (for example `openssl rand -base64 24`) before starting the server.",
        ));
    }
    match register(
        pool,
        RegisterIn {
            email: credentials.email.clone(),
            name: credentials.name.clone(),
            password: credentials.password.clone(),
        },
    )
    .await
    {
        Ok(created) => tracing::info!(email = %created.email, "bootstrapped the first account"),
        // Another request created the first account between the count and the
        // insert. Bootstrap is a no-op once any user exists, not an error.
        Err(ServiceError::Forbidden(_)) => {}
        Err(err) => return Err(err),
    }
    Ok(())
}
