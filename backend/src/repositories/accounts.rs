//! User persistence.
use sqlx::SqlitePool;

use crate::error::{ApiResult, ServiceError};

pub struct AuthUser {
    pub id: i64,
    pub email: String,
    pub name: String,
    pub password_hash: String,
}

pub async fn count_users(pool: &SqlitePool) -> ApiResult<i64> {
    let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await?;
    Ok(n)
}

/// Insert the instance's first account, or nothing when any account already
/// exists. The existence check lives in the same SQL statement as the insert,
/// so concurrent registration requests cannot both pass a prior count check.
pub async fn insert_first_user(
    pool: &SqlitePool,
    email: &str,
    name: &str,
    password_hash: &str,
    created_at: &str,
) -> ApiResult<Option<i64>> {
    let id: Option<i64> = sqlx::query_scalar(
        "INSERT INTO users (email, name, password_hash, created_at)
         SELECT ?, ?, ?, ?
         WHERE NOT EXISTS (SELECT 1 FROM users)
         RETURNING id",
    )
    .bind(email)
    .bind(name)
    .bind(password_hash)
    .bind(created_at)
    .fetch_optional(pool)
    .await?;
    Ok(id)
}

pub async fn find_auth_user(pool: &SqlitePool, email: &str) -> ApiResult<Option<AuthUser>> {
    let row: Option<(i64, String, String, String)> =
        sqlx::query_as("SELECT id, email, name, password_hash FROM users WHERE email = ?")
            .bind(email)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|(id, email, name, password_hash)| AuthUser {
        id,
        email,
        name,
        password_hash,
    }))
}

pub async fn find_auth_user_by_id(pool: &SqlitePool, user_id: i64) -> ApiResult<Option<AuthUser>> {
    let row: Option<(i64, String, String, String)> =
        sqlx::query_as("SELECT id, email, name, password_hash FROM users WHERE id = ?")
            .bind(user_id)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|(id, email, name, password_hash)| AuthUser {
        id,
        email,
        name,
        password_hash,
    }))
}

/// Replace the password hash and revoke every session for the account in one
/// transaction. A failure at either step rolls both back, so a changed password
/// can never leave an old session valid.
pub async fn update_password_and_revoke_sessions(
    pool: &SqlitePool,
    user_id: i64,
    password_hash: &str,
) -> ApiResult<()> {
    let mut tx = pool.begin().await?;
    let updated = sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
        .bind(password_hash)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    if updated.rows_affected() == 0 {
        return Err(ServiceError::Unauthorized("Please log in.".into()));
    }
    sqlx::query("DELETE FROM sessions WHERE user_id = ?")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}
