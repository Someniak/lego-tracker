//! Part-name cache persistence.
use sqlx::SqlitePool;

use crate::error::ApiResult;

pub async fn find_cached_part(
    pool: &SqlitePool,
    part_number: &str,
) -> ApiResult<Option<(String, String, String, i64)>> {
    let row: Option<(String, String, String, i64)> = sqlx::query_as(
        "SELECT part_number, name, material, found FROM part_catalog WHERE part_number = ?",
    )
    .bind(part_number)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

pub async fn load_source_body(pool: &SqlitePool, source_key: &str) -> ApiResult<Option<String>> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT body FROM part_catalog_source WHERE source_key = ?")
            .bind(source_key)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|(body,)| body))
}

pub async fn save_source_body(
    pool: &SqlitePool,
    source_key: &str,
    body: &str,
    fetched_at: &str,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO part_catalog_source (source_key, body, byte_size, fetched_at)
         VALUES (?, ?, ?, ?)
         ON CONFLICT (source_key) DO UPDATE SET body = excluded.body,
                                               byte_size = excluded.byte_size,
                                               fetched_at = excluded.fetched_at",
    )
    .bind(source_key)
    .bind(body)
    .bind(body.len() as i64)
    .bind(fetched_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn save_part(
    pool: &SqlitePool,
    part_number: &str,
    name: &str,
    material: &str,
    found: bool,
    fetched_at: &str,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO part_catalog (part_number, name, material, found, fetched_at)
         VALUES (?, ?, ?, ?, ?)
         ON CONFLICT (part_number) DO UPDATE SET name = excluded.name,
                                                material = excluded.material,
                                                found = excluded.found,
                                                fetched_at = excluded.fetched_at",
    )
    .bind(part_number)
    .bind(name)
    .bind(material)
    .bind(if found { 1i64 } else { 0i64 })
    .bind(fetched_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn stats(pool: &SqlitePool) -> ApiResult<(i64, i64, bool)> {
    let (resolved,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM part_catalog WHERE found = 1")
        .fetch_one(pool)
        .await?;
    let (misses,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM part_catalog WHERE found = 0")
        .fetch_one(pool)
        .await?;
    let (has_source,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM part_catalog_source WHERE byte_size > 0")
            .fetch_one(pool)
            .await?;
    Ok((resolved, misses, has_source > 0))
}
