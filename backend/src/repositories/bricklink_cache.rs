//! Optional BrickLink API cache persistence.
use sqlx::SqlitePool;

use crate::error::ApiResult;

pub async fn load(
    pool: &SqlitePool,
    cache_key: &str,
    cutoff_rfc3339: &str,
) -> ApiResult<Option<String>> {
    let row: Option<(String,)> = sqlx::query_as(
        "SELECT payload FROM bricklink_cache WHERE cache_key = ? AND fetched_at > ?",
    )
    .bind(cache_key)
    .bind(cutoff_rfc3339)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(payload,)| payload))
}

pub async fn save(
    pool: &SqlitePool,
    cache_key: &str,
    payload: &str,
    fetched_at: &str,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO bricklink_cache (cache_key, payload, fetched_at) VALUES (?, ?, ?)
         ON CONFLICT (cache_key) DO UPDATE SET payload = excluded.payload,
                                               fetched_at = excluded.fetched_at",
    )
    .bind(cache_key)
    .bind(payload)
    .bind(fetched_at)
    .execute(pool)
    .await?;
    Ok(())
}
