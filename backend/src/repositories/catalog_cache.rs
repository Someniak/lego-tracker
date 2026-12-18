//! Permanent catalog-page cache persistence.
use sqlx::SqlitePool;

use crate::error::ApiResult;

pub async fn count_pages(pool: &SqlitePool) -> ApiResult<i64> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM catalog_cache")
        .fetch_one(pool)
        .await?;
    Ok(count)
}

/// Load a cached page together with the timestamp it was stored at.
///
/// The timestamp travels with the payload so a cache hit reports when the
/// catalog was actually read rather than pretending it was read now.
pub async fn load_page(pool: &SqlitePool, cache_key: &str) -> ApiResult<Option<(String, String)>> {
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT payload, fetched_at FROM catalog_cache WHERE cache_key = ?")
            .bind(cache_key)
            .fetch_optional(pool)
            .await?;
    Ok(row)
}

pub async fn save_page(
    pool: &SqlitePool,
    cache_key: &str,
    payload: &str,
    fetched_at: &str,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO catalog_cache (cache_key, payload, fetched_at) VALUES (?, ?, ?)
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
