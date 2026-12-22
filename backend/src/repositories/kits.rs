//! Kit persistence and collection aggregates.
use std::collections::HashMap;

use sqlx::SqlitePool;

use crate::error::ApiResult;
use crate::models::{ConditionCount, KitId, KitIn, KitOut, KitRow, MarketSnapshot, OwnerId};

/// The aggregates every kit read needs, written once because the collection
/// screen, the kit detail and the storage overview must agree on what "owned"
/// means: a live copy multiplied by its quantity, valued at the appraised price
/// when there is one, else the latest collected market figure for its condition,
/// else the set's retail price.
const KIT_SELECT: &str = r#"
SELECT k.id, k.set_number, k.name, k.theme, k.release_year,
       k.piece_count, k.minifig_count, k.retail_price_cents, k.notes,
       k.created_at, k.updated_at,
       k.market_new_cents, k.market_used_cents, k.market_fetched_at,
       COALESCE(agg.copies, 0)                        AS owned_count,
       CAST(ROUND(COALESCE(agg.copies, 0) * k.piece_count) AS INTEGER) AS owned_pieces,
       CAST(ROUND(COALESCE(agg.value, 0)) AS INTEGER) AS owned_value_cents,
       CAST(ROUND(COALESCE(agg.spent, 0)) AS INTEGER) AS spent_cents,
       COALESCE(agg.paid_known, 0)                    AS paid_known,
       CASE COALESCE(agg.condition_rank, 9)
            WHEN 0 THEN 'complete'
            WHEN 1 THEN 'built'
            WHEN 2 THEN 'sealed'
            WHEN 3 THEN 'incomplete'
            ELSE ''
       END                                            AS condition
  FROM kits k
  LEFT JOIN (
      SELECT c.kit_id,
             CAST(ROUND(TOTAL(c.quantity)) AS INTEGER)                AS copies,
             CAST(ROUND(TOTAL(c.quantity * COALESCE(
                     c.value_cents,
                     CASE WHEN c.condition = 'sealed'
                          THEN k2.market_new_cents
                          ELSE k2.market_used_cents END,
                     NULLIF(k2.retail_price_cents, 0)
                 ))) AS INTEGER)                                      AS value,
             CAST(ROUND(TOTAL(c.quantity * COALESCE(
                     CASE WHEN c.is_gift = 1
                          THEN NULLIF(k2.retail_price_cents, 0)
                          WHEN c.purchase_price_recorded = 1
                          THEN c.purchase_price_cents END,
                     NULLIF(k2.retail_price_cents, 0),
                     0
                 ))) AS INTEGER)                                      AS spent,
             MAX(CASE WHEN k2.retail_price_cents > 0
                            OR (c.is_gift = 0 AND c.purchase_price_recorded = 1)
                      THEN 1 ELSE 0 END)                             AS paid_known,
             MIN(CASE c.condition
                     WHEN 'complete'   THEN 0
                     WHEN 'built'      THEN 1
                     WHEN 'sealed'     THEN 2
                     WHEN 'incomplete' THEN 3
                     ELSE 4
                 END)                                                 AS condition_rank
        FROM copies c
        JOIN kits k2 ON k2.id = c.kit_id
       WHERE c.is_deleted = 0 AND c.sold_at IS NULL
       GROUP BY c.kit_id
  ) agg ON agg.kit_id = k.id
"#;

#[derive(sqlx::FromRow)]
struct KitOutRow {
    id: i64,
    set_number: String,
    name: String,
    theme: String,
    release_year: Option<i64>,
    piece_count: i64,
    minifig_count: i64,
    retail_price_cents: i64,
    notes: String,
    created_at: String,
    updated_at: String,
    owned_count: i64,
    owned_pieces: i64,
    owned_value_cents: i64,
    spent_cents: i64,
    paid_known: i64,
    condition: String,
    market_new_cents: Option<i64>,
    market_used_cents: Option<i64>,
    market_fetched_at: Option<String>,
}

impl From<KitOutRow> for KitOut {
    fn from(r: KitOutRow) -> Self {
        KitOut {
            kit: KitRow {
                id: r.id,
                set_number: r.set_number,
                name: r.name,
                theme: r.theme,
                release_year: r.release_year,
                piece_count: r.piece_count,
                minifig_count: r.minifig_count,
                retail_price_cents: r.retail_price_cents,
                notes: r.notes,
                created_at: r.created_at,
                updated_at: r.updated_at,
            },
            owned_count: r.owned_count,
            owned_pieces: r.owned_pieces,
            owned_value_cents: r.owned_value_cents,
            spent_cents: r.spent_cents,
            paid_known: r.paid_known != 0,
            condition: r.condition,
            conditions: Vec::new(),
            market_new_cents: r.market_new_cents,
            market_used_cents: r.market_used_cents,
            market_fetched_at: r.market_fetched_at,
            market_is_stale: false,
        }
    }
}

#[derive(sqlx::FromRow)]
struct KitConditionRow {
    kit_id: i64,
    condition: String,
    copies: i64,
}

fn condition_rank(condition: &str) -> u8 {
    match condition {
        "sealed" => 0,
        "complete" => 1,
        "built" => 2,
        "incomplete" => 3,
        _ => 4,
    }
}

/// Attach each live kit's per-condition box counts in one query, so a card
/// with two sealed and one built copy can name both tags with their counts.
async fn attach_conditions(
    pool: &SqlitePool,
    owner_id: OwnerId,
    kits: &mut [KitOut],
) -> ApiResult<()> {
    if kits.is_empty() {
        return Ok(());
    }
    let rows: Vec<KitConditionRow> = sqlx::query_as(
        r#"
        SELECT c.kit_id, c.condition,
               CAST(ROUND(COALESCE(TOTAL(c.quantity), 0)) AS INTEGER) AS copies
          FROM copies c
          JOIN kits k ON k.id = c.kit_id
         WHERE c.owner_id = ? AND c.is_deleted = 0 AND c.sold_at IS NULL
           AND k.owner_id = ? AND k.is_deleted = 0
         GROUP BY c.kit_id, c.condition
        "#,
    )
    .bind(owner_id.get())
    .bind(owner_id.get())
    .fetch_all(pool)
    .await?;

    let mut by_kit: HashMap<i64, Vec<ConditionCount>> = HashMap::new();
    for row in rows {
        by_kit.entry(row.kit_id).or_default().push(ConditionCount {
            condition: row.condition,
            copies: row.copies,
        });
    }
    for counts in by_kit.values_mut() {
        counts.sort_by(|a, b| {
            condition_rank(&a.condition)
                .cmp(&condition_rank(&b.condition))
                .then_with(|| a.condition.cmp(&b.condition))
        });
    }
    for kit in kits {
        if let Some(counts) = by_kit.remove(&kit.kit.id) {
            kit.conditions = counts;
        }
    }
    Ok(())
}

pub async fn list_kits(
    pool: &SqlitePool,
    owner_id: OwnerId,
    search: Option<&str>,
    theme: Option<&str>,
    sort: &str,
) -> ApiResult<Vec<KitOut>> {
    // `sort` is a closed set: the ORDER BY fragment is picked from these arms,
    // never interpolated from the request string.
    let order = match sort {
        "name" => "k.name COLLATE NOCASE ASC",
        "pieces" => "owned_pieces DESC, k.piece_count DESC, k.name COLLATE NOCASE ASC",
        "value" => "owned_value_cents DESC, k.name COLLATE NOCASE ASC",
        "recent" => "k.created_at DESC, k.id DESC",
        _ => "k.set_number ASC",
    };

    let sql = format!(
        "{KIT_SELECT} \
          WHERE k.owner_id = ? AND k.is_deleted = 0 \
            AND (? IS NULL OR k.set_number LIKE '%' || ? || '%' ESCAPE '\\' \
                 OR k.name LIKE '%' || ? || '%' ESCAPE '\\' \
                 OR k.theme LIKE '%' || ? || '%' ESCAPE '\\') \
            AND (? IS NULL OR k.theme = ?) \
          ORDER BY {order}"
    );

    let search = search
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(super::escape_like);
    let theme = theme.map(str::trim).filter(|s| !s.is_empty());

    // `sort` is a closed set and the rest is constant SQL fragments, so the
    // constructed query string is safe from injection.
    let rows: Vec<KitOutRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(owner_id.get())
        .bind(search.as_deref())
        .bind(search.as_deref())
        .bind(search.as_deref())
        .bind(search.as_deref())
        .bind(theme)
        .bind(theme)
        .fetch_all(pool)
        .await?;

    let mut kits: Vec<KitOut> = rows.into_iter().map(KitOut::from).collect();
    attach_conditions(pool, owner_id, &mut kits).await?;
    Ok(kits)
}

pub async fn find_kit(
    pool: &SqlitePool,
    owner_id: OwnerId,
    kit_id: KitId,
) -> ApiResult<Option<KitOut>> {
    let sql = format!("{KIT_SELECT} WHERE k.owner_id = ? AND k.id = ? AND k.is_deleted = 0");
    let row: Option<KitOutRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(owner_id.get())
        .bind(kit_id.get())
        .fetch_optional(pool)
        .await?;
    let mut kits: Vec<KitOut> = row.into_iter().map(KitOut::from).collect();
    attach_conditions(pool, owner_id, &mut kits).await?;
    Ok(kits.pop())
}

pub async fn list_themes(pool: &SqlitePool, owner_id: OwnerId) -> ApiResult<Vec<String>> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT DISTINCT theme FROM kits
          WHERE owner_id = ? AND is_deleted = 0 AND theme <> ''
          ORDER BY theme COLLATE NOCASE",
    )
    .bind(owner_id.get())
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|(t,)| t).collect())
}

pub async fn find_listed_id_by_set_number(
    pool: &SqlitePool,
    owner_id: OwnerId,
    set_number: &str,
) -> ApiResult<Option<i64>> {
    let row: Option<(i64,)> = sqlx::query_as(
        "SELECT id FROM kits WHERE owner_id = ? AND set_number = ? AND is_deleted = 0",
    )
    .bind(owner_id.get())
    .bind(set_number)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(id,)| id))
}

pub async fn find_other_id_by_set_number(
    pool: &SqlitePool,
    owner_id: OwnerId,
    set_number: &str,
    exclude_id: i64,
) -> ApiResult<Option<i64>> {
    let row: Option<(i64,)> = sqlx::query_as(
        "SELECT id FROM kits
          WHERE owner_id = ? AND set_number = ? AND is_deleted = 0 AND id <> ?",
    )
    .bind(owner_id.get())
    .bind(set_number)
    .bind(exclude_id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(id,)| id))
}

pub async fn insert_kit(
    pool: &SqlitePool,
    owner_id: OwnerId,
    input: &KitIn,
    set_number: &str,
    now: &str,
    market: Option<&MarketSnapshot>,
) -> ApiResult<KitId> {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO kits (owner_id, set_number, name, theme, release_year, piece_count,
                           minifig_count, retail_price_cents, notes, created_at, updated_at,
                           market_new_cents, market_used_cents, market_fetched_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         RETURNING id",
    )
    .bind(owner_id.get())
    .bind(set_number)
    .bind(input.name.trim())
    .bind(input.theme.trim())
    .bind(input.release_year)
    .bind(input.piece_count)
    .bind(input.minifig_count)
    .bind(input.retail_price_cents)
    .bind(input.notes.trim())
    .bind(now)
    .bind(now)
    .bind(market.and_then(|m| m.new_cents))
    .bind(market.and_then(|m| m.used_cents))
    .bind(market.map(|m| m.fetched_at.as_str()))
    .fetch_one(pool)
    .await?;
    Ok(KitId::new(id))
}

pub async fn update_kit(
    pool: &SqlitePool,
    owner_id: OwnerId,
    kit_id: KitId,
    input: &KitIn,
    set_number: &str,
    now: &str,
) -> ApiResult<u64> {
    let affected = sqlx::query(
        "UPDATE kits
            SET set_number = ?, name = ?, theme = ?, release_year = ?, piece_count = ?,
                minifig_count = ?, retail_price_cents = ?, notes = ?, updated_at = ?
          WHERE id = ? AND owner_id = ? AND is_deleted = 0",
    )
    .bind(set_number)
    .bind(input.name.trim())
    .bind(input.theme.trim())
    .bind(input.release_year)
    .bind(input.piece_count)
    .bind(input.minifig_count)
    .bind(input.retail_price_cents)
    .bind(input.notes.trim())
    .bind(now)
    .bind(kit_id.get())
    .bind(owner_id.get())
    .execute(pool)
    .await?
    .rows_affected();
    Ok(affected)
}

/// Replace a kit's market snapshot from the newest data available in the two
/// caches. Used when a kit's set number is corrected.
pub async fn replace_market_snapshot_for_kit(
    pool: &SqlitePool,
    owner_id: OwnerId,
    kit_id: KitId,
    market: Option<&MarketSnapshot>,
) -> ApiResult<u64> {
    let affected = sqlx::query(
        "UPDATE kits
            SET market_new_cents = ?, market_used_cents = ?, market_fetched_at = ?
          WHERE id = ? AND owner_id = ? AND is_deleted = 0",
    )
    .bind(market.and_then(|m| m.new_cents))
    .bind(market.and_then(|m| m.used_cents))
    .bind(market.map(|m| m.fetched_at.as_str()))
    .bind(kit_id.get())
    .bind(owner_id.get())
    .execute(pool)
    .await?
    .rows_affected();
    Ok(affected)
}

/// Store a collected catalog snapshot on the owner's kit for that normalised set
/// number, unless the kit already carries newer market data.
pub async fn update_market_snapshot_for_set(
    pool: &SqlitePool,
    owner_id: OwnerId,
    normalized_set_number: &str,
    market: &MarketSnapshot,
) -> ApiResult<u64> {
    let affected = sqlx::query(
        "UPDATE kits
            SET market_new_cents = ?, market_used_cents = ?, market_fetched_at = ?
          WHERE owner_id = ? AND is_deleted = 0
            AND CASE WHEN instr(trim(set_number), '-') = 0
                     THEN trim(set_number) || '-1'
                     ELSE trim(set_number) END = ?
            AND (market_fetched_at IS NULL OR market_fetched_at < ?)",
    )
    .bind(market.new_cents)
    .bind(market.used_cents)
    .bind(&market.fetched_at)
    .bind(owner_id.get())
    .bind(normalized_set_number)
    .bind(&market.fetched_at)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(affected)
}

/// Store a collected rescan snapshot on one kit unless it already has newer
/// market data.
pub async fn update_market_snapshot_for_kit(
    pool: &SqlitePool,
    owner_id: OwnerId,
    kit_id: KitId,
    market: &MarketSnapshot,
) -> ApiResult<u64> {
    let affected = sqlx::query(
        "UPDATE kits
            SET market_new_cents = ?, market_used_cents = ?, market_fetched_at = ?
          WHERE id = ? AND owner_id = ? AND is_deleted = 0
            AND (market_fetched_at IS NULL OR market_fetched_at < ?)",
    )
    .bind(market.new_cents)
    .bind(market.used_cents)
    .bind(&market.fetched_at)
    .bind(kit_id.get())
    .bind(owner_id.get())
    .bind(&market.fetched_at)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(affected)
}

pub async fn soft_delete_kit(
    pool: &SqlitePool,
    owner_id: OwnerId,
    kit_id: KitId,
    now: &str,
) -> ApiResult<u64> {
    let affected = sqlx::query(
        "UPDATE kits SET is_deleted = 1, updated_at = ?
          WHERE id = ? AND owner_id = ? AND is_deleted = 0",
    )
    .bind(now)
    .bind(kit_id.get())
    .bind(owner_id.get())
    .execute(pool)
    .await?
    .rows_affected();
    Ok(affected)
}
