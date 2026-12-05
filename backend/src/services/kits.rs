/** Kit CRUD + the collection queries that join kits to the copies you own.
 *
 * Handlers stay thin: validate the shape, call one of these, return the row. Any
 * rule that is not "the client sent nonsense" lives here.
 */
use chrono::{Datelike, Utc};
use sqlx::SqlitePool;

use crate::error::{ApiResult, ServiceError};
use crate::models::{KitIn, KitOut, KitRow};

/// The aggregates every kit read needs, written once because the collection
/// screen, the kit detail and the storage overview must agree on what "owned"
/// means: a live copy multiplied by its quantity, valued at the appraised price
/// when there is one and at the set's retail price otherwise.
///
/// The `copies` subquery aggregates ONLY copies; the multiplication by
/// `k.piece_count` happens in the outer select, so no column is read outside a
/// `GROUP BY` and the result cannot depend on which row SQLite happens to pick.
const KIT_SELECT: &str = r#"
SELECT k.id, k.set_number, k.name, k.theme, k.release_year,
       k.piece_count, k.minifig_count, k.retail_price_cents, k.notes,
       k.created_at, k.updated_at,
       COALESCE(agg.copies, 0)                        AS owned_count,
       COALESCE(agg.copies, 0) * k.piece_count        AS owned_pieces,
       COALESCE(agg.value, 0)                         AS owned_value_cents,
       COALESCE(agg.spent, 0)                         AS spent_cents,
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
             SUM(c.quantity)                                          AS copies,
             SUM(c.quantity * COALESCE(c.value_cents, k2.retail_price_cents)) AS value,
             SUM(c.quantity * c.purchase_price_cents)                 AS spent,
             -- The condition shown on a card: the copy you can most usefully act
             -- on, ranked so one number decides it.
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

/// Kits the user still lists. Soft-deleted kits never appear.
pub async fn list_kits(
    pool: &SqlitePool,
    owner_id: i64,
    search: Option<&str>,
    theme: Option<&str>,
    sort: &str,
) -> ApiResult<Vec<KitOut>> {
    // `sort` is a closed set: the ORDER BY fragment is picked from these arms,
    // never interpolated from the request string.
    let order = match sort {
        "name" => "k.name COLLATE NOCASE ASC",
        // Owned pieces first (that is the collection's own size), then the set's
        // piece count, so sets with no copy yet still order by how big they are
        // instead of collapsing into one undifferentiated block of zeros.
        "pieces" => "owned_pieces DESC, k.piece_count DESC, k.name COLLATE NOCASE ASC",
        "value" => "owned_value_cents DESC, k.name COLLATE NOCASE ASC",
        "recent" => "k.created_at DESC, k.id DESC",
        _ => "k.set_number ASC",
    };

    let sql = format!(
        "{KIT_SELECT} \
          WHERE k.owner_id = ? AND k.is_deleted = 0 \
            AND (? IS NULL OR k.set_number LIKE '%' || ? || '%' \
                 OR k.name LIKE '%' || ? || '%' OR k.theme LIKE '%' || ? || '%') \
            AND (? IS NULL OR k.theme = ?) \
          ORDER BY {order}"
    );

    let search = search.map(str::trim).filter(|s| !s.is_empty());
    let theme = theme.map(str::trim).filter(|s| !s.is_empty());

    let rows: Vec<KitOutRow> = sqlx::query_as(&sql)
        .bind(owner_id)
        .bind(search)
        .bind(search)
        .bind(search)
        .bind(search)
        .bind(theme)
        .bind(theme)
        .fetch_all(pool)
        .await?;

    Ok(rows.into_iter().map(KitOut::from).collect())
}

/// The flat row the query above returns; it becomes a `KitOut` (which flattens
/// the catalog fields) on the way out.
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
    condition: String,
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
            condition: r.condition,
        }
    }
}

pub async fn get_kit(pool: &SqlitePool, owner_id: i64, kit_id: i64) -> ApiResult<KitOut> {
    let sql = format!("{KIT_SELECT} WHERE k.owner_id = ? AND k.id = ? AND k.is_deleted = 0");
    let row: Option<KitOutRow> = sqlx::query_as(&sql)
        .bind(owner_id)
        .bind(kit_id)
        .fetch_optional(pool)
        .await?;
    row.map(KitOut::from)
        .ok_or_else(|| ServiceError::not_found("kit_not_found", "No such kit."))
}

/// Every distinct theme in the user's catalog, for the filter pills.
pub async fn list_themes(pool: &SqlitePool, owner_id: i64) -> ApiResult<Vec<String>> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT DISTINCT theme FROM kits
          WHERE owner_id = ? AND is_deleted = 0 AND theme <> ''
          ORDER BY theme COLLATE NOCASE",
    )
    .bind(owner_id)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|(t,)| t).collect())
}

fn validate_set_number(value: &str) -> ApiResult<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(ServiceError::bad_request(
            "invalid_set_number",
            "A set number is required.",
        ));
    }
    if trimmed.len() > 32 {
        return Err(ServiceError::bad_request(
            "invalid_set_number",
            "That set number is too long.",
        ));
    }
    Ok(trimmed.to_string())
}

fn validate_kit(input: &KitIn) -> ApiResult<()> {
    if input.name.trim().is_empty() {
        return Err(ServiceError::bad_request(
            "invalid_name",
            "A name is required.",
        ));
    }
    if input.piece_count < 0 || input.minifig_count < 0 || input.retail_price_cents < 0 {
        return Err(ServiceError::bad_request(
            "invalid_numbers",
            "Counts and prices cannot be negative.",
        ));
    }
    if let Some(year) = input.release_year {
        // 1949 is the first LEGO brick system; anything past next year is a typo,
        // not an announced product.
        let next_year = Utc::now().year() as i64 + 1;
        if !(1949..=next_year).contains(&year) {
            return Err(ServiceError::bad_request(
                "invalid_year",
                "That release year is not a real one.",
            ));
        }
    }
    Ok(())
}

pub async fn create_kit(pool: &SqlitePool, owner_id: i64, input: KitIn) -> ApiResult<KitOut> {
    validate_kit(&input)?;
    let set_number = validate_set_number(&input.set_number)?;

    // Checked explicitly so the message names the set, instead of the generic
    // "That record already exists." the unique-index backstop would produce.
    let existing: Option<(i64,)> = sqlx::query_as(
        "SELECT id FROM kits WHERE owner_id = ? AND set_number = ? AND is_deleted = 0",
    )
    .bind(owner_id)
    .bind(&set_number)
    .fetch_optional(pool)
    .await?;
    if existing.is_some() {
        return Err(ServiceError::conflict(
            "duplicate_set_number",
            format!("Set {set_number} is already in your collection."),
        ));
    }

    let now = Utc::now().to_rfc3339();
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO kits (owner_id, set_number, name, theme, release_year, piece_count,
                           minifig_count, retail_price_cents, notes, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         RETURNING id",
    )
    .bind(owner_id)
    .bind(&set_number)
    .bind(input.name.trim())
    .bind(input.theme.trim())
    .bind(input.release_year)
    .bind(input.piece_count)
    .bind(input.minifig_count)
    .bind(input.retail_price_cents)
    .bind(input.notes.trim())
    .bind(&now)
    .bind(&now)
    .fetch_one(pool)
    .await?;

    get_kit(pool, owner_id, id).await
}

pub async fn update_kit(
    pool: &SqlitePool,
    owner_id: i64,
    kit_id: i64,
    input: KitIn,
) -> ApiResult<KitOut> {
    validate_kit(&input)?;
    let set_number = validate_set_number(&input.set_number)?;

    // A set number may be corrected, but not onto one that is already listed.
    let clash: Option<(i64,)> = sqlx::query_as(
        "SELECT id FROM kits
          WHERE owner_id = ? AND set_number = ? AND is_deleted = 0 AND id <> ?",
    )
    .bind(owner_id)
    .bind(&set_number)
    .bind(kit_id)
    .fetch_optional(pool)
    .await?;
    if clash.is_some() {
        return Err(ServiceError::conflict(
            "duplicate_set_number",
            format!("Set {set_number} is already in your collection."),
        ));
    }

    let now = Utc::now().to_rfc3339();
    let affected = sqlx::query(
        "UPDATE kits
            SET set_number = ?, name = ?, theme = ?, release_year = ?, piece_count = ?,
                minifig_count = ?, retail_price_cents = ?, notes = ?, updated_at = ?
          WHERE id = ? AND owner_id = ? AND is_deleted = 0",
    )
    .bind(&set_number)
    .bind(input.name.trim())
    .bind(input.theme.trim())
    .bind(input.release_year)
    .bind(input.piece_count)
    .bind(input.minifig_count)
    .bind(input.retail_price_cents)
    .bind(input.notes.trim())
    .bind(&now)
    .bind(kit_id)
    .bind(owner_id)
    .execute(pool)
    .await?
    .rows_affected();

    if affected == 0 {
        return Err(ServiceError::not_found("kit_not_found", "No such kit."));
    }
    get_kit(pool, owner_id, kit_id).await
}

/// Soft delete: the row stays, so the sold ledger and any past total remain
/// readable. Copies are not cascaded — they stop counting because their kit is
/// gone from every read.
pub async fn delete_kit(pool: &SqlitePool, owner_id: i64, kit_id: i64) -> ApiResult<()> {
    let now = Utc::now().to_rfc3339();
    let affected = sqlx::query(
        "UPDATE kits SET is_deleted = 1, updated_at = ?
          WHERE id = ? AND owner_id = ? AND is_deleted = 0",
    )
    .bind(&now)
    .bind(kit_id)
    .bind(owner_id)
    .execute(pool)
    .await?
    .rows_affected();

    if affected == 0 {
        return Err(ServiceError::not_found("kit_not_found", "No such kit."));
    }
    Ok(())
}
