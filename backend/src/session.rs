/** Session plumbing: the `CurrentUser` extractor and the cookie helpers.
 *
 * A handler that takes `CurrentUser` is authenticated by construction — there is
 * no way to forget the check, and no router-level guard to keep in sync with the
 * route table.
 */
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum_extra::extract::cookie::{Cookie, CookieJar};
use chrono::Utc;

use crate::error::ServiceError;
use crate::state::AppState;

/// The authenticated collector. `id` is all a handler needs to scope queries.
#[derive(Debug, Clone)]
pub struct CurrentUser {
    pub id: i64,
    pub email: String,
    pub name: String,
}

impl FromRequestParts<AppState> for CurrentUser {
    type Rejection = ServiceError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let jar = CookieJar::from_headers(&parts.headers);
        let cookie_name = &state.config.cookie_name;
        let token = jar
            .get(cookie_name)
            .map(|c| c.value().to_string())
            .ok_or_else(|| ServiceError::Unauthorized("Please log in.".into()))?;

        let hash = crate::auth::hash_session_token(&token);
        let now = Utc::now().timestamp();

        let row: Option<(i64, String, String)> = sqlx::query_as(
            "SELECT u.id, u.email, u.name
               FROM sessions s
               JOIN users u ON u.id = s.user_id
              WHERE s.token_hash = ? AND s.expires_at > ?",
        )
        .bind(&hash)
        .bind(now)
        .fetch_optional(&state.db)
        .await?;

        let (id, email, name) =
            row.ok_or_else(|| ServiceError::Unauthorized("Please log in.".into()))?;

        Ok(CurrentUser { id, email, name })
    }
}

/// Build the `Set-Cookie` for a fresh session.
pub fn session_cookie(state: &AppState, token: String) -> Cookie<'static> {
    let mut cookie = Cookie::new(state.config.cookie_name.clone(), token);
    cookie.set_path("/");
    cookie.set_http_only(true);
    cookie.set_same_site(state.config.cookie_same_site);
    cookie.set_secure(state.config.cookie_secure);
    // Match the server-side row: both expire at the same moment, so the browser
    // and the database cannot disagree about whether the session is alive.
    cookie.set_max_age(time::Duration::seconds(state.config.session_ttl_secs));
    cookie
}

/// The cookie that clears the session on logout.
pub fn cleared_cookie(state: &AppState) -> Cookie<'static> {
    let mut cookie = Cookie::new(state.config.cookie_name.clone(), "");
    cookie.set_path("/");
    cookie.set_http_only(true);
    cookie.set_same_site(state.config.cookie_same_site);
    cookie.set_secure(state.config.cookie_secure);
    cookie.set_max_age(time::Duration::seconds(0));
    cookie
}

/// Create a session row and return the raw token for the cookie.
pub async fn create_session(state: &AppState, user_id: i64) -> Result<String, ServiceError> {
    let (token, hash) = crate::auth::new_session_token();
    let now = Utc::now();
    let expires = now.timestamp() + state.config.session_ttl_secs;
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, created_at, expires_at) VALUES (?, ?, ?, ?)",
    )
    .bind(&hash)
    .bind(user_id)
    .bind(now.to_rfc3339())
    .bind(expires)
    .execute(&state.db)
    .await?;
    Ok(token)
}

/// Drop the session row behind this cookie value (logout).
pub async fn delete_session(state: &AppState, token: &str) -> Result<(), ServiceError> {
    let hash = crate::auth::hash_session_token(token);
    sqlx::query("DELETE FROM sessions WHERE token_hash = ?")
        .bind(hash)
        .execute(&state.db)
        .await?;
    Ok(())
}

/// Read the raw token out of a cookie jar, for the logout handler.
pub fn token_from_jar(state: &AppState, jar: &CookieJar) -> Option<String> {
    jar.get(&state.config.cookie_name)
        .map(|c| c.value().to_string())
}

/// Housekeeping: drop sessions that are past their expiry. Called on boot, so a
/// long-lived database does not accumulate dead rows.
pub async fn purge_expired_sessions(state: &AppState) -> Result<u64, ServiceError> {
    let now = Utc::now().timestamp();
    let result = sqlx::query("DELETE FROM sessions WHERE expires_at <= ?")
        .bind(now)
        .execute(&state.db)
        .await?;
    Ok(result.rows_affected())
}
