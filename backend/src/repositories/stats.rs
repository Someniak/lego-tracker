//! Dashboard aggregate queries.
use sqlx::SqlitePool;

use crate::error::ApiResult;
use crate::models::OwnerId;

pub async fn kit_totals(
    pool: &SqlitePool,
    owner_id: OwnerId,
) -> ApiResult<(i64, i64, i64, i64, i64, i64)> {
    let row = sqlx::query_as(
        r#"
        SELECT
          (SELECT COUNT(*) FROM kits WHERE owner_id = ? AND is_deleted = 0),
          COALESCE(SUM(c.quantity), 0),
          COALESCE(SUM(c.quantity * k.piece_count), 0),
          COALESCE(SUM(c.quantity * COALESCE(
              c.value_cents,
              CASE WHEN c.condition = 'sealed'
                   THEN k.market_new_cents
                   ELSE k.market_used_cents END,
              NULLIF(k.retail_price_cents, 0)
          )), 0),
          COALESCE(SUM(c.quantity * COALESCE(
              CASE WHEN c.is_gift = 1
                   THEN NULLIF(k.retail_price_cents, 0)
                   WHEN c.purchase_price_recorded = 1
                   THEN c.purchase_price_cents END,
              NULLIF(k.retail_price_cents, 0),
              0
          )), 0),
          COALESCE(MAX(CASE WHEN k.retail_price_cents > 0
                            OR (c.is_gift = 0 AND c.purchase_price_recorded = 1)
                       THEN 1 ELSE 0 END), 0)
          FROM copies c
          JOIN kits k ON k.id = c.kit_id
         WHERE c.owner_id = ? AND c.is_deleted = 0 AND c.sold_at IS NULL
           AND k.is_deleted = 0
        "#,
    )
    .bind(owner_id.get())
    .bind(owner_id.get())
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn sold_totals(pool: &SqlitePool, owner_id: OwnerId) -> ApiResult<(i64, i64)> {
    let row = sqlx::query_as(
        r#"
        SELECT COALESCE(SUM(c.quantity), 0),
               COALESCE(SUM(c.quantity * c.sold_price_cents), 0)
          FROM copies c
          JOIN kits k ON k.id = c.kit_id
         WHERE c.owner_id = ? AND c.is_deleted = 0 AND c.sold_at IS NOT NULL
           AND c.sold_price_cents IS NOT NULL
           AND k.is_deleted = 0 AND k.owner_id = c.owner_id
        "#,
    )
    .bind(owner_id.get())
    .fetch_one(pool)
    .await?;
    Ok(row)
}

pub async fn theme_totals(
    pool: &SqlitePool,
    owner_id: OwnerId,
) -> ApiResult<Vec<(String, i64, i64, i64)>> {
    let rows = sqlx::query_as(
        r#"
        SELECT COALESCE(NULLIF(k.theme, ''), '—') AS theme,
               COUNT(DISTINCT k.id),
               COALESCE(SUM(c.quantity * k.piece_count), 0),
               COALESCE(SUM(c.quantity * COALESCE(
                   c.value_cents,
                   CASE WHEN c.condition = 'sealed'
                        THEN k.market_new_cents
                        ELSE k.market_used_cents END,
                   NULLIF(k.retail_price_cents, 0)
               )), 0)
          FROM kits k
          LEFT JOIN copies c
                 ON c.kit_id = k.id AND c.is_deleted = 0 AND c.sold_at IS NULL
         WHERE k.owner_id = ? AND k.is_deleted = 0
         GROUP BY COALESCE(NULLIF(k.theme, ''), '—')
         ORDER BY 4 DESC, 1 COLLATE NOCASE
        "#,
    )
    .bind(owner_id.get())
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn condition_totals(
    pool: &SqlitePool,
    owner_id: OwnerId,
) -> ApiResult<Vec<(String, i64, i64, i64, i64)>> {
    let rows = sqlx::query_as(
        r#"
        SELECT c.condition,
               COALESCE(SUM(c.quantity), 0),
               COALESCE(SUM(c.quantity * COALESCE(
                   c.value_cents,
                   CASE WHEN c.condition = 'sealed'
                        THEN k.market_new_cents
                        ELSE k.market_used_cents END,
                   NULLIF(k.retail_price_cents, 0)
               )), 0),
               COALESCE(SUM(c.quantity * COALESCE(
                   CASE WHEN c.is_gift = 1
                        THEN NULLIF(k.retail_price_cents, 0)
                        WHEN c.purchase_price_recorded = 1
                        THEN c.purchase_price_cents END,
                   NULLIF(k.retail_price_cents, 0),
                   0
               )), 0),
               COALESCE(MAX(CASE WHEN k.retail_price_cents > 0
                                  OR (c.is_gift = 0 AND c.purchase_price_recorded = 1)
                             THEN 1 ELSE 0 END), 0)
          FROM copies c
          JOIN kits k ON k.id = c.kit_id
         WHERE c.owner_id = ? AND c.is_deleted = 0 AND c.sold_at IS NULL
           AND k.is_deleted = 0
         GROUP BY c.condition
         ORDER BY 3 DESC
        "#,
    )
    .bind(owner_id.get())
    .fetch_all(pool)
    .await?;
    Ok(rows)
}
