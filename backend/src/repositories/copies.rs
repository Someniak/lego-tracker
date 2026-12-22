//! Copy persistence and joined kit context.
use sqlx::SqlitePool;

use crate::error::ApiResult;
use crate::models::{CopyIn, CopyOut, CopyRow, KitId, OwnerId};

const COPY_SELECT: &str = r#"
SELECT c.id, c.kit_id, c.condition, c.quantity, c.purchase_price_cents,
       c.purchase_price_recorded, c.is_gift,
       c.purchase_date, c.value_cents, c.storage_location, c.notes,
       c.sold_at, c.sold_price_cents, c.created_at, c.updated_at,
       k.name       AS kit_name,
       k.set_number AS set_number,
       COALESCE(
           c.value_cents,
           CASE WHEN c.condition = 'sealed'
                THEN k.market_new_cents
                ELSE k.market_used_cents END,
           NULLIF(k.retail_price_cents, 0)
       )                                                            AS effective_value_cents,
       CASE WHEN COALESCE(
                     c.value_cents,
                     CASE WHEN c.condition = 'sealed'
                          THEN k.market_new_cents
                          ELSE k.market_used_cents END,
                     NULLIF(k.retail_price_cents, 0)
                 ) IS NULL THEN NULL
            ELSE CAST(ROUND(c.quantity * COALESCE(
                     c.value_cents,
                     CASE WHEN c.condition = 'sealed'
                          THEN k.market_new_cents
                          ELSE k.market_used_cents END,
                     NULLIF(k.retail_price_cents, 0)
                 )) AS INTEGER) END                                AS total_value_cents,
       CASE WHEN c.is_gift = 1 AND k.retail_price_cents > 0 THEN k.retail_price_cents
            WHEN c.is_gift = 1 THEN NULL
            WHEN c.purchase_price_recorded = 1 THEN c.purchase_price_cents
            WHEN k.retail_price_cents > 0 THEN k.retail_price_cents
            ELSE NULL END                                          AS effective_paid_cents,
       CASE WHEN c.is_gift = 1 AND k.retail_price_cents > 0 THEN 'gift'
            WHEN c.is_gift = 1 THEN 'none'
            WHEN c.purchase_price_recorded = 1 THEN 'recorded'
            WHEN k.retail_price_cents > 0 THEN 'retail'
            ELSE 'none' END                                        AS paid_source,
       CASE WHEN c.value_cents IS NOT NULL THEN 'manual'
            WHEN (CASE WHEN c.condition = 'sealed'
                       THEN k.market_new_cents
                       ELSE k.market_used_cents END) IS NOT NULL THEN 'market'
            WHEN k.retail_price_cents > 0 THEN 'retail'
            ELSE 'none' END                                        AS value_source,
       CASE WHEN c.value_cents IS NULL
                 AND (CASE WHEN c.condition = 'sealed'
                           THEN k.market_new_cents
                           ELSE k.market_used_cents END) IS NOT NULL
            THEN k.market_fetched_at
            ELSE NULL END                                          AS value_fetched_at,
       CASE WHEN c.sold_at IS NULL THEN 0 ELSE 1 END                AS is_sold
  FROM copies c
  JOIN kits k ON k.id = c.kit_id AND k.is_deleted = 0
"#;

#[derive(sqlx::FromRow)]
struct CopyOutRow {
    id: i64,
    kit_id: i64,
    condition: String,
    quantity: i64,
    purchase_price_cents: i64,
    purchase_price_recorded: i64,
    is_gift: i64,
    purchase_date: Option<String>,
    value_cents: Option<i64>,
    storage_location: String,
    notes: String,
    sold_at: Option<String>,
    sold_price_cents: Option<i64>,
    created_at: String,
    updated_at: String,
    kit_name: String,
    set_number: String,
    effective_value_cents: Option<i64>,
    effective_paid_cents: Option<i64>,
    paid_source: String,
    total_value_cents: Option<i64>,
    value_source: String,
    value_fetched_at: Option<String>,
    is_sold: i64,
}

impl From<CopyOutRow> for CopyOut {
    fn from(r: CopyOutRow) -> Self {
        CopyOut {
            copy: CopyRow {
                id: r.id,
                kit_id: r.kit_id,
                condition: r.condition,
                quantity: r.quantity,
                purchase_price_cents: r.purchase_price_cents,
                purchase_price_recorded: r.purchase_price_recorded != 0,
                is_gift: r.is_gift != 0,
                purchase_date: r.purchase_date,
                value_cents: r.value_cents,
                storage_location: r.storage_location,
                notes: r.notes,
                sold_at: r.sold_at,
                sold_price_cents: r.sold_price_cents,
                created_at: r.created_at,
                updated_at: r.updated_at,
            },
            kit_name: r.kit_name,
            set_number: r.set_number,
            total_value_cents: r.total_value_cents,
            effective_value_cents: r.effective_value_cents,
            effective_paid_cents: r.effective_paid_cents,
            paid_source: r.paid_source,
            value_source: r.value_source,
            value_fetched_at: r.value_fetched_at,
            value_is_stale: false,
            is_sold: r.is_sold != 0,
        }
    }
}

pub async fn list_copies(
    pool: &SqlitePool,
    owner_id: OwnerId,
    kit_id: Option<KitId>,
    include_sold: bool,
    include_removed: bool,
) -> ApiResult<Vec<CopyOut>> {
    let sql = format!(
        "{COPY_SELECT} \
          WHERE c.owner_id = ? \
            AND (? IS NULL OR c.kit_id = ?) \
            AND (? = 1 OR c.sold_at IS NULL) \
            AND (? = 1 OR c.is_deleted = 0) \
          ORDER BY c.sold_at IS NOT NULL, c.created_at DESC, c.id DESC"
    );
    let kit_filter = kit_id.map(KitId::get);
    let rows: Vec<CopyOutRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(owner_id.get())
        .bind(kit_filter)
        .bind(kit_filter)
        .bind(include_sold as i64)
        .bind(include_removed as i64)
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(CopyOut::from).collect())
}

pub async fn find_copy(
    pool: &SqlitePool,
    owner_id: OwnerId,
    copy_id: i64,
) -> ApiResult<Option<CopyOut>> {
    let sql = format!("{COPY_SELECT} WHERE c.owner_id = ? AND c.id = ? AND c.is_deleted = 0");
    let row: Option<CopyOutRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(owner_id.get())
        .bind(copy_id)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(CopyOut::from))
}

pub async fn kit_exists(pool: &SqlitePool, owner_id: OwnerId, kit_id: KitId) -> ApiResult<bool> {
    let found: Option<(i64,)> =
        sqlx::query_as("SELECT id FROM kits WHERE id = ? AND owner_id = ? AND is_deleted = 0")
            .bind(kit_id.get())
            .bind(owner_id.get())
            .fetch_optional(pool)
            .await?;
    Ok(found.is_some())
}

pub async fn insert_copy(
    pool: &SqlitePool,
    owner_id: OwnerId,
    kit_id: KitId,
    input: &CopyIn,
    now: &str,
) -> ApiResult<i64> {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO copies (kit_id, owner_id, condition, quantity, purchase_price_cents,
                             purchase_price_recorded, is_gift, purchase_date, value_cents,
                             storage_location, notes, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         RETURNING id",
    )
    .bind(kit_id.get())
    .bind(owner_id.get())
    .bind(&input.condition)
    .bind(input.quantity)
    .bind(input.purchase_price_cents.unwrap_or(0))
    .bind(i64::from(input.purchase_price_cents.is_some()))
    .bind(i64::from(input.is_gift))
    .bind(input.purchase_date.as_deref().filter(|s| !s.is_empty()))
    .bind(input.value_cents)
    .bind(input.storage_location.trim())
    .bind(input.notes.trim())
    .bind(now)
    .bind(now)
    .fetch_one(pool)
    .await?;
    Ok(id)
}

pub async fn update_copy(
    pool: &SqlitePool,
    owner_id: OwnerId,
    copy_id: i64,
    input: &CopyIn,
    now: &str,
) -> ApiResult<u64> {
    let affected = sqlx::query(
        "UPDATE copies
            SET condition = ?, quantity = ?, purchase_price_cents = ?,
                purchase_price_recorded = ?, is_gift = ?, purchase_date = ?,
                value_cents = ?, storage_location = ?, notes = ?, updated_at = ?
          WHERE id = ? AND owner_id = ? AND is_deleted = 0
            AND EXISTS (
                SELECT 1 FROM kits k
                 WHERE k.id = copies.kit_id
                   AND k.owner_id = copies.owner_id
                   AND k.is_deleted = 0
            )",
    )
    .bind(&input.condition)
    .bind(input.quantity)
    .bind(input.purchase_price_cents.unwrap_or(0))
    .bind(i64::from(input.purchase_price_cents.is_some()))
    .bind(i64::from(input.is_gift))
    .bind(input.purchase_date.as_deref().filter(|s| !s.is_empty()))
    .bind(input.value_cents)
    .bind(input.storage_location.trim())
    .bind(input.notes.trim())
    .bind(now)
    .bind(copy_id)
    .bind(owner_id.get())
    .execute(pool)
    .await?
    .rows_affected();
    Ok(affected)
}

pub async fn mark_sold(
    pool: &SqlitePool,
    owner_id: OwnerId,
    copy_id: i64,
    sold_at: &str,
    sold_price_cents: i64,
    now: &str,
) -> ApiResult<u64> {
    let affected = sqlx::query(
        "UPDATE copies SET sold_at = ?, sold_price_cents = ?, updated_at = ?
          WHERE id = ? AND owner_id = ? AND is_deleted = 0 AND sold_at IS NULL
            AND EXISTS (
                SELECT 1 FROM kits k
                 WHERE k.id = copies.kit_id
                   AND k.owner_id = copies.owner_id
                   AND k.is_deleted = 0
            )",
    )
    .bind(sold_at)
    .bind(sold_price_cents)
    .bind(now)
    .bind(copy_id)
    .bind(owner_id.get())
    .execute(pool)
    .await?
    .rows_affected();
    Ok(affected)
}

pub async fn find_sold_at(
    pool: &SqlitePool,
    owner_id: OwnerId,
    copy_id: i64,
) -> ApiResult<Option<Option<String>>> {
    let row: Option<(Option<String>,)> = sqlx::query_as(
        "SELECT c.sold_at
           FROM copies c
           JOIN kits k ON k.id = c.kit_id
          WHERE c.id = ? AND c.owner_id = ? AND c.is_deleted = 0
            AND k.is_deleted = 0",
    )
    .bind(copy_id)
    .bind(owner_id.get())
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(sold_at,)| sold_at))
}

pub async fn mark_unsold(
    pool: &SqlitePool,
    owner_id: OwnerId,
    copy_id: i64,
    now: &str,
) -> ApiResult<u64> {
    let affected = sqlx::query(
        "UPDATE copies SET sold_at = NULL, sold_price_cents = NULL, updated_at = ?
          WHERE id = ? AND owner_id = ? AND is_deleted = 0 AND sold_at IS NOT NULL
            AND EXISTS (
                SELECT 1 FROM kits k
                 WHERE k.id = copies.kit_id
                   AND k.owner_id = copies.owner_id
                   AND k.is_deleted = 0
            )",
    )
    .bind(now)
    .bind(copy_id)
    .bind(owner_id.get())
    .execute(pool)
    .await?
    .rows_affected();
    Ok(affected)
}

pub async fn soft_delete_copy(
    pool: &SqlitePool,
    owner_id: OwnerId,
    copy_id: i64,
    now: &str,
) -> ApiResult<u64> {
    let affected = sqlx::query(
        "UPDATE copies SET is_deleted = 1, updated_at = ?
          WHERE id = ? AND owner_id = ? AND is_deleted = 0
            AND EXISTS (
                SELECT 1 FROM kits k
                 WHERE k.id = copies.kit_id
                   AND k.owner_id = copies.owner_id
                   AND k.is_deleted = 0
            )",
    )
    .bind(now)
    .bind(copy_id)
    .bind(owner_id.get())
    .execute(pool)
    .await?
    .rows_affected();
    Ok(affected)
}
