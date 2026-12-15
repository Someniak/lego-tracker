//! Liveness database check.
use sqlx::SqlitePool;

use crate::error::ApiResult;

pub async fn ping(pool: &SqlitePool) -> ApiResult<bool> {
    sqlx::query_scalar::<_, i64>("SELECT 1")
        .fetch_one(pool)
        .await?;
    Ok(true)
}
