/** Loose-part inventory: the bulk pieces you own on top of the kits.
 *
 * Counted, not catalogued piece by piece — a row is "300 of Brick 2x4 in Light
 * Bluish Gray, worth 3c each", which is how a bulk collection is actually held.
 * Value is per unit, so a quantity change re-prices the row.
 */
use chrono::Utc;
use sqlx::SqlitePool;

use crate::error::{ApiResult, ServiceError};
use crate::models::{PartIn, PartOut, PartRow};

const PART_SELECT: &str = r#"
SELECT id, part_number, name, color, category, quantity, unit_value_cents,
       storage_location, notes, created_at, updated_at,
       quantity * unit_value_cents AS total_value_cents
  FROM parts
"#;

#[derive(sqlx::FromRow)]
struct PartOutRow {
    id: i64,
    part_number: String,
    name: String,
    color: String,
    category: String,
    quantity: i64,
    unit_value_cents: i64,
    storage_location: String,
    notes: String,
    created_at: String,
    updated_at: String,
    total_value_cents: i64,
}

impl From<PartOutRow> for PartOut {
    fn from(r: PartOutRow) -> Self {
        PartOut {
            part: PartRow {
                id: r.id,
                part_number: r.part_number,
                name: r.name,
                color: r.color,
                category: r.category,
                quantity: r.quantity,
                unit_value_cents: r.unit_value_cents,
                storage_location: r.storage_location,
                notes: r.notes,
                created_at: r.created_at,
                updated_at: r.updated_at,
            },
            total_value_cents: r.total_value_cents,
        }
    }
}

pub async fn list_parts(
    pool: &SqlitePool,
    owner_id: i64,
    search: Option<&str>,
    category: Option<&str>,
) -> ApiResult<Vec<PartOut>> {
    let sql = format!(
        "{PART_SELECT} \
          WHERE owner_id = ? AND is_deleted = 0 \
            AND (? IS NULL OR name LIKE '%' || ? || '%' \
                 OR color LIKE '%' || ? || '%' OR part_number LIKE '%' || ? || '%') \
            AND (? IS NULL OR category = ?) \
          ORDER BY name COLLATE NOCASE, color COLLATE NOCASE"
    );
    let search = search.map(str::trim).filter(|s| !s.is_empty());
    let category = category.map(str::trim).filter(|s| !s.is_empty());

    let rows: Vec<PartOutRow> = sqlx::query_as(&sql)
        .bind(owner_id)
        .bind(search)
        .bind(search)
        .bind(search)
        .bind(search)
        .bind(category)
        .bind(category)
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(PartOut::from).collect())
}

pub async fn get_part(pool: &SqlitePool, owner_id: i64, part_id: i64) -> ApiResult<PartOut> {
    let sql = format!("{PART_SELECT} WHERE owner_id = ? AND id = ? AND is_deleted = 0");
    let row: Option<PartOutRow> = sqlx::query_as(&sql)
        .bind(owner_id)
        .bind(part_id)
        .fetch_optional(pool)
        .await?;
    row.map(PartOut::from)
        .ok_or_else(|| ServiceError::not_found("part_not_found", "No such part."))
}

fn validate_part(input: &PartIn) -> ApiResult<()> {
    if input.name.trim().is_empty() {
        return Err(ServiceError::bad_request(
            "invalid_name",
            "A name is required.",
        ));
    }
    if input.quantity < 0 {
        return Err(ServiceError::bad_request(
            "invalid_quantity",
            "A quantity cannot be negative.",
        ));
    }
    if input.unit_value_cents < 0 {
        return Err(ServiceError::bad_request(
            "invalid_numbers",
            "A unit value cannot be negative.",
        ));
    }
    Ok(())
}

pub async fn create_part(pool: &SqlitePool, owner_id: i64, input: PartIn) -> ApiResult<PartOut> {
    validate_part(&input)?;
    let now = Utc::now().to_rfc3339();
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO parts (owner_id, part_number, name, color, category, quantity,
                            unit_value_cents, storage_location, notes, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         RETURNING id",
    )
    .bind(owner_id)
    .bind(input.part_number.trim())
    .bind(input.name.trim())
    .bind(input.color.trim())
    .bind(input.category.trim())
    .bind(input.quantity)
    .bind(input.unit_value_cents)
    .bind(input.storage_location.trim())
    .bind(input.notes.trim())
    .bind(&now)
    .bind(&now)
    .fetch_one(pool)
    .await?;
    get_part(pool, owner_id, id).await
}

pub async fn update_part(
    pool: &SqlitePool,
    owner_id: i64,
    part_id: i64,
    input: PartIn,
) -> ApiResult<PartOut> {
    validate_part(&input)?;
    let now = Utc::now().to_rfc3339();
    let affected = sqlx::query(
        "UPDATE parts
            SET part_number = ?, name = ?, color = ?, category = ?, quantity = ?,
                unit_value_cents = ?, storage_location = ?, notes = ?, updated_at = ?
          WHERE id = ? AND owner_id = ? AND is_deleted = 0",
    )
    .bind(input.part_number.trim())
    .bind(input.name.trim())
    .bind(input.color.trim())
    .bind(input.category.trim())
    .bind(input.quantity)
    .bind(input.unit_value_cents)
    .bind(input.storage_location.trim())
    .bind(input.notes.trim())
    .bind(&now)
    .bind(part_id)
    .bind(owner_id)
    .execute(pool)
    .await?
    .rows_affected();

    if affected == 0 {
        return Err(ServiceError::not_found("part_not_found", "No such part."));
    }
    get_part(pool, owner_id, part_id).await
}

/// Nudge a quantity by `delta` (the +/- buttons on the parts list).
///
/// Clamped at zero rather than rejected: a minus tap on a row that already reads
/// zero is a no-op, not an error the UI has to explain.
pub async fn adjust_part(
    pool: &SqlitePool,
    owner_id: i64,
    part_id: i64,
    delta: i64,
) -> ApiResult<PartOut> {
    if delta == 0 {
        return Err(ServiceError::bad_request(
            "invalid_delta",
            "Nothing to adjust.",
        ));
    }
    let now = Utc::now().to_rfc3339();
    let affected = sqlx::query(
        "UPDATE parts
            SET quantity = MAX(0, quantity + ?), updated_at = ?
          WHERE id = ? AND owner_id = ? AND is_deleted = 0",
    )
    .bind(delta)
    .bind(&now)
    .bind(part_id)
    .bind(owner_id)
    .execute(pool)
    .await?
    .rows_affected();

    if affected == 0 {
        return Err(ServiceError::not_found("part_not_found", "No such part."));
    }
    get_part(pool, owner_id, part_id).await
}

pub async fn delete_part(pool: &SqlitePool, owner_id: i64, part_id: i64) -> ApiResult<()> {
    let now = Utc::now().to_rfc3339();
    let affected = sqlx::query(
        "UPDATE parts SET is_deleted = 1, updated_at = ?
          WHERE id = ? AND owner_id = ? AND is_deleted = 0",
    )
    .bind(&now)
    .bind(part_id)
    .bind(owner_id)
    .execute(pool)
    .await?
    .rows_affected();

    if affected == 0 {
        return Err(ServiceError::not_found("part_not_found", "No such part."));
    }
    Ok(())
}
