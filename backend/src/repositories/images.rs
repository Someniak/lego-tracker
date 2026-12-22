//! Image cache persistence.
use sqlx::SqlitePool;

use crate::error::ApiResult;

pub async fn read_image(
    pool: &SqlitePool,
    image_key: &str,
) -> ApiResult<Option<(String, Vec<u8>, i64)>> {
    let row: Option<(String, Vec<u8>, i64)> =
        sqlx::query_as("SELECT content_type, bytes, missing FROM images WHERE image_key = ?")
            .bind(image_key)
            .fetch_optional(pool)
            .await?;
    Ok(row)
}

pub async fn save_image(
    pool: &SqlitePool,
    image_key: &str,
    kind: &str,
    source_url: &str,
    content_type: &str,
    bytes: &[u8],
    fetched_at: &str,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO images (image_key, kind, source_url, content_type, bytes, byte_size, fetched_at, missing)
         VALUES (?, ?, ?, ?, ?, ?, ?, 0)
         ON CONFLICT (image_key) DO UPDATE SET
             source_url = excluded.source_url,
             content_type = excluded.content_type,
             bytes = excluded.bytes,
             byte_size = excluded.byte_size,
             fetched_at = excluded.fetched_at,
             missing = 0",
    )
    .bind(image_key)
    .bind(kind)
    .bind(source_url)
    .bind(content_type)
    .bind(bytes)
    .bind(bytes.len() as i64)
    .bind(fetched_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn save_missing_image(
    pool: &SqlitePool,
    image_key: &str,
    kind: &str,
    fetched_at: &str,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO images (image_key, kind, source_url, content_type, bytes, byte_size, fetched_at, missing)
         VALUES (?, ?, '', '', X'', 0, ?, 1)
         ON CONFLICT (image_key) DO NOTHING",
    )
    .bind(image_key)
    .bind(kind)
    .bind(fetched_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn stats(pool: &SqlitePool) -> ApiResult<(i64, i64)> {
    let row: (i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), CAST(ROUND(COALESCE(TOTAL(byte_size), 0)) AS INTEGER)
           FROM images WHERE missing = 0",
    )
    .fetch_one(pool)
    .await?;
    Ok(row)
}
