//! Pricing persistence: kit ownership aggregates and the price cache.
use sqlx::SqlitePool;

use crate::error::ApiResult;
use crate::integrations::model::Quote;
use crate::models::OwnerId;

/// A kit row plus its owned-copy counts: the collection data pricing needs.
#[derive(sqlx::FromRow)]
pub struct PriceKitRow {
    pub id: i64,
    pub set_number: String,
    pub name: String,
    pub theme: String,
    pub retail_price_cents: i64,
    pub owned_count: i64,
    pub sealed_count: i64,
    pub opened_count: i64,
}

/// A quote as it sits in the cache: the figures, and when they were read.
pub struct CachedQuote {
    pub quote: Quote,
    pub fetched_at: String,
}

const PRICE_KIT_SELECT: &str = r#"
SELECT k.id, k.set_number, k.name, k.theme, k.retail_price_cents,
       COALESCE(agg.copies, 0) AS owned_count,
       COALESCE(agg.sealed, 0) AS sealed_count,
       COALESCE(agg.opened, 0) AS opened_count
  FROM kits k
  LEFT JOIN (
      SELECT c.kit_id,
             CAST(ROUND(TOTAL(c.quantity)) AS INTEGER) AS copies,
             CAST(ROUND(TOTAL(CASE WHEN c.condition = 'sealed' THEN c.quantity ELSE 0 END)) AS INTEGER) AS sealed,
             CAST(ROUND(TOTAL(CASE WHEN c.condition = 'sealed' THEN 0 ELSE c.quantity END)) AS INTEGER) AS opened
        FROM copies c
       WHERE c.is_deleted = 0 AND c.sold_at IS NULL
       GROUP BY c.kit_id
  ) agg ON agg.kit_id = k.id
"#;

pub async fn list_price_kits(pool: &SqlitePool, owner_id: OwnerId) -> ApiResult<Vec<PriceKitRow>> {
    let sql = format!(
        "{PRICE_KIT_SELECT} \
         WHERE k.owner_id = ? AND k.is_deleted = 0 \
         ORDER BY k.set_number COLLATE NOCASE ASC"
    );
    let rows = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(owner_id.get())
        .fetch_all(pool)
        .await?;
    Ok(rows)
}

pub async fn find_price_kit(
    pool: &SqlitePool,
    owner_id: OwnerId,
    raw_set_number: &str,
    normalized: &str,
) -> ApiResult<Option<PriceKitRow>> {
    let sql = format!(
        "{PRICE_KIT_SELECT} \
         WHERE k.owner_id = ? AND k.is_deleted = 0 \
           AND k.set_number IN (?, ?)"
    );
    let row = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(owner_id.get())
        .bind(raw_set_number.trim())
        .bind(normalized)
        .fetch_optional(pool)
        .await?;
    Ok(row)
}

pub async fn list_owned_sets(
    pool: &SqlitePool,
    owner_id: OwnerId,
) -> ApiResult<Vec<(String, String)>> {
    let sets: Vec<(String, String)> = sqlx::query_as(
        "SELECT set_number, name FROM kits
          WHERE owner_id = ? AND is_deleted = 0
          ORDER BY set_number COLLATE NOCASE ASC",
    )
    .bind(owner_id.get())
    .fetch_all(pool)
    .await?;
    Ok(sets)
}

pub async fn save_quote(
    pool: &SqlitePool,
    set_number: &str,
    sources: &str,
    payload: &str,
    fetched_at: &str,
    record_history: bool,
) -> ApiResult<()> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO price_cache (set_number, source, payload, fetched_at)
         VALUES (?, ?, ?, ?)
         ON CONFLICT (set_number) DO UPDATE SET source = excluded.source,
                                                payload = excluded.payload,
                                                fetched_at = excluded.fetched_at",
    )
    .bind(set_number)
    .bind(sources)
    .bind(payload)
    .bind(fetched_at)
    .execute(&mut *tx)
    .await?;

    if record_history {
        sqlx::query(
            "INSERT INTO price_history (set_number, source, payload, fetched_at)
             VALUES (?, ?, ?, ?)",
        )
        .bind(set_number)
        .bind(sources)
        .bind(payload)
        .bind(fetched_at)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Historical quote payloads for one normalised set number, newest first.
pub async fn load_price_history(
    pool: &SqlitePool,
    set_number: &str,
) -> ApiResult<Vec<(String, String)>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT payload, fetched_at FROM price_history
          WHERE set_number = ?
          ORDER BY fetched_at DESC, id DESC",
    )
    .bind(set_number)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Return `(set_number, payload, fetched_at)` rows for the requested set numbers.
///
/// Chunked because SQLite has a hard limit on bound parameters.
pub async fn load_quote_rows(
    pool: &SqlitePool,
    numbers: &[String],
) -> ApiResult<Vec<(String, String, String)>> {
    const CHUNK: usize = 200;
    let mut out = Vec::with_capacity(numbers.len());

    for chunk in numbers.chunks(CHUNK) {
        if chunk.is_empty() {
            continue;
        }
        let placeholders = vec!["?"; chunk.len()].join(",");
        let sql = format!(
            "SELECT set_number, payload, fetched_at FROM price_cache
              WHERE set_number IN ({placeholders})"
        );
        let mut query = sqlx::query_as::<_, (String, String, String)>(sqlx::AssertSqlSafe(sql));
        for number in chunk {
            query = query.bind(number);
        }
        out.extend(query.fetch_all(pool).await?);
    }
    Ok(out)
}
