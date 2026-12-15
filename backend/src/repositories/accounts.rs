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

pub async fn insert_user(
    pool: &SqlitePool,
    email: &str,
    name: &str,
    password_hash: &str,
    created_at: &str,
) -> ApiResult<i64> {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO users (email, name, password_hash, created_at)
         VALUES (?, ?, ?, ?)
         RETURNING id",
    )
    .bind(email)
    .bind(name)
    .bind(password_hash)
    .bind(created_at)
    .fetch_one(pool)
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
