//! Loose-part persistence.
use sqlx::SqlitePool;

use crate::error::ApiResult;
use crate::models::{OwnerId, PartIn, PartOut, PartRow};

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
    owner_id: OwnerId,
    search: Option<&str>,
    category: Option<&str>,
) -> ApiResult<Vec<PartOut>> {
    let sql = format!(
        "{PART_SELECT} \
          WHERE owner_id = ? AND is_deleted = 0 \
            AND (? IS NULL OR name LIKE '%' || ? || '%' ESCAPE '\\' \
                 OR color LIKE '%' || ? || '%' ESCAPE '\\' \
                 OR part_number LIKE '%' || ? || '%' ESCAPE '\\') \
            AND (? IS NULL OR category = ?) \
          ORDER BY name COLLATE NOCASE, color COLLATE NOCASE"
    );
    let search = search
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(super::escape_like);
    let category = category.map(str::trim).filter(|s| !s.is_empty());

    let rows: Vec<PartOutRow> = sqlx::query_as(&sql)
        .bind(owner_id.get())
        .bind(search.as_deref())
        .bind(search.as_deref())
        .bind(search.as_deref())
        .bind(search.as_deref())
        .bind(category)
        .bind(category)
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(PartOut::from).collect())
}

pub async fn find_part(
    pool: &SqlitePool,
    owner_id: OwnerId,
    part_id: i64,
) -> ApiResult<Option<PartOut>> {
    let sql = format!("{PART_SELECT} WHERE owner_id = ? AND id = ? AND is_deleted = 0");
    let row: Option<PartOutRow> = sqlx::query_as(&sql)
        .bind(owner_id.get())
        .bind(part_id)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(PartOut::from))
}

pub async fn insert_part(
    pool: &SqlitePool,
    owner_id: OwnerId,
    input: &PartIn,
    now: &str,
) -> ApiResult<i64> {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO parts (owner_id, part_number, name, color, category, quantity,
                            unit_value_cents, storage_location, notes, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         RETURNING id",
    )
    .bind(owner_id.get())
    .bind(input.part_number.trim())
    .bind(input.name.trim())
    .bind(input.color.trim())
    .bind(input.category.trim())
    .bind(input.quantity)
    .bind(input.unit_value_cents)
    .bind(input.storage_location.trim())
    .bind(input.notes.trim())
    .bind(now)
    .bind(now)
    .fetch_one(pool)
    .await?;
    Ok(id)
}

pub async fn update_part(
    pool: &SqlitePool,
    owner_id: OwnerId,
    part_id: i64,
    input: &PartIn,
    now: &str,
) -> ApiResult<u64> {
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
    .bind(now)
    .bind(part_id)
    .bind(owner_id.get())
    .execute(pool)
    .await?
    .rows_affected();
    Ok(affected)
}

pub async fn adjust_part(
    pool: &SqlitePool,
    owner_id: OwnerId,
    part_id: i64,
    delta: i64,
    now: &str,
) -> ApiResult<u64> {
    let affected = sqlx::query(
        "UPDATE parts
            SET quantity = MAX(0, quantity + ?), updated_at = ?
          WHERE id = ? AND owner_id = ? AND is_deleted = 0",
    )
    .bind(delta)
    .bind(now)
    .bind(part_id)
    .bind(owner_id.get())
    .execute(pool)
    .await?
    .rows_affected();
    Ok(affected)
}

pub async fn soft_delete_part(
    pool: &SqlitePool,
    owner_id: OwnerId,
    part_id: i64,
    now: &str,
) -> ApiResult<u64> {
    let affected = sqlx::query(
        "UPDATE parts SET is_deleted = 1, updated_at = ?
          WHERE id = ? AND owner_id = ? AND is_deleted = 0",
    )
    .bind(now)
    .bind(part_id)
    .bind(owner_id.get())
    .execute(pool)
    .await?
    .rows_affected();
    Ok(affected)
}
