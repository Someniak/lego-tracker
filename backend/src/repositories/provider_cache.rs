//! Generic TTL cache persistence for optional keyed provider responses.
//!
//! Rows are namespaced by `provider_id` so any keyed provider can share the
//! table without key collisions; payloads stay opaque JSON strings owned by the
//! provider that wrote them.
use sqlx::SqlitePool;

use crate::error::ApiResult;

pub async fn load(
    pool: &SqlitePool,
    provider_id: &str,
    cache_key: &str,
    cutoff_rfc3339: &str,
) -> ApiResult<Option<String>> {
    let row: Option<(String,)> = sqlx::query_as(
        "SELECT payload FROM provider_cache
         WHERE provider_id = ? AND cache_key = ? AND fetched_at > ?",
    )
    .bind(provider_id)
    .bind(cache_key)
    .bind(cutoff_rfc3339)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(payload,)| payload))
}

pub async fn save(
    pool: &SqlitePool,
    provider_id: &str,
    cache_key: &str,
    payload: &str,
    fetched_at: &str,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO provider_cache (provider_id, cache_key, payload, fetched_at)
         VALUES (?, ?, ?, ?)
         ON CONFLICT (provider_id, cache_key) DO UPDATE SET payload = excluded.payload,
                                                           fetched_at = excluded.fetched_at",
    )
    .bind(provider_id)
    .bind(cache_key)
    .bind(payload)
    .bind(fetched_at)
    .execute(pool)
    .await?;
    Ok(())
}
