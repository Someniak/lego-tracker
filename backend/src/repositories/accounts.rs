//! User persistence.
use sqlx::SqlitePool;

use crate::error::ApiResult;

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
