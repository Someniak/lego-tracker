/** Copy CRUD: the physical boxes you own, attached to a catalog kit.
 *
 * A copy is where money actually lives — purchase price, appraised value, sale
 * price. Kits carry the set's own facts (piece count, retail price) so those are
 * never retyped per box.
 */
use chrono::Utc;
use sqlx::SqlitePool;

use crate::error::{ApiResult, ServiceError};
use crate::models::{CopyIn, CopyOut, CopyRow, SellIn};

/// Conditions the schema accepts. Kept as a list so a typo is a 400 instead of a
/// condition nothing filters on.
pub const CONDITIONS: [&str; 4] = ["sealed", "complete", "built", "incomplete"];

/// One copy joined with its kit's name/number and the two computed values the
/// list screens show. The effective value falls back to retail so a copy that
/// was never appraised still contributes to the collection's worth.
const COPY_SELECT: &str = r#"
SELECT c.id, c.kit_id, c.condition, c.quantity, c.purchase_price_cents,
       c.purchase_date, c.value_cents, c.storage_location, c.notes,
       c.sold_at, c.sold_price_cents, c.created_at, c.updated_at,
       k.name       AS kit_name,
       k.set_number AS set_number,
       COALESCE(c.value_cents, k.retail_price_cents)               AS effective_value_cents,
       c.quantity * COALESCE(c.value_cents, k.retail_price_cents)  AS total_value_cents,
       CASE WHEN c.sold_at IS NULL THEN 0 ELSE 1 END                AS is_sold
  FROM copies c
  JOIN kits k ON k.id = c.kit_id
"#;

#[derive(sqlx::FromRow)]
struct CopyOutRow {
    id: i64,
    kit_id: i64,
    condition: String,
    quantity: i64,
    purchase_price_cents: i64,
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
    effective_value_cents: i64,
    total_value_cents: i64,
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
            is_sold: r.is_sold != 0,
        }
    }
}

/// Copies of one kit, or every copy the user owns when `kit_id` is None.
/// `include_sold` decides whether the sold ledger rides along.
pub async fn list_copies(
    pool: &SqlitePool,
    owner_id: i64,
    kit_id: Option<i64>,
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
    let rows: Vec<CopyOutRow> = sqlx::query_as(&sql)
        .bind(owner_id)
        .bind(kit_id)
        .bind(kit_id)
        .bind(include_sold as i64)
        .bind(include_removed as i64)
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(CopyOut::from).collect())
}

pub async fn get_copy(pool: &SqlitePool, owner_id: i64, copy_id: i64) -> ApiResult<CopyOut> {
    let sql = format!("{COPY_SELECT} WHERE c.owner_id = ? AND c.id = ? AND c.is_deleted = 0");
    let row: Option<CopyOutRow> = sqlx::query_as(&sql)
        .bind(owner_id)
        .bind(copy_id)
        .fetch_optional(pool)
        .await?;
    row.map(CopyOut::from)
        .ok_or_else(|| ServiceError::not_found("copy_not_found", "No such copy."))
}

fn validate_copy(input: &CopyIn) -> ApiResult<()> {
    if input.quantity < 1 {
        return Err(ServiceError::bad_request(
            "invalid_quantity",
            "A copy needs at least one box.",
        ));
    }
    if input.purchase_price_cents < 0 {
        return Err(ServiceError::bad_request(
            "invalid_numbers",
            "Prices cannot be negative.",
        ));
    }
    if let Some(value) = input.value_cents {
        if value < 0 {
            return Err(ServiceError::bad_request(
                "invalid_numbers",
                "Prices cannot be negative.",
            ));
        }
    }
    if !CONDITIONS.contains(&input.condition.as_str()) {
        return Err(ServiceError::bad_request(
            "invalid_condition",
            format!("Unknown condition \"{}\".", input.condition),
        ));
    }
    Ok(())
}

/// The kit must exist and belong to the caller — checked here rather than via a
/// foreign key alone, so a copy can never be hung on someone else's kit.
async fn assert_kit_owned(pool: &SqlitePool, owner_id: i64, kit_id: i64) -> ApiResult<()> {
    let found: Option<(i64,)> =
        sqlx::query_as("SELECT id FROM kits WHERE id = ? AND owner_id = ? AND is_deleted = 0")
            .bind(kit_id)
            .bind(owner_id)
            .fetch_optional(pool)
            .await?;
    if found.is_none() {
        return Err(ServiceError::not_found("kit_not_found", "No such kit."));
    }
    Ok(())
}

pub async fn create_copy(
    pool: &SqlitePool,
    owner_id: i64,
    kit_id: i64,
    input: CopyIn,
) -> ApiResult<CopyOut> {
    validate_copy(&input)?;
    assert_kit_owned(pool, owner_id, kit_id).await?;

    let now = Utc::now().to_rfc3339();
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO copies (kit_id, owner_id, condition, quantity, purchase_price_cents,
                             purchase_date, value_cents, storage_location, notes,
                             created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         RETURNING id",
    )
    .bind(kit_id)
    .bind(owner_id)
    .bind(&input.condition)
    .bind(input.quantity)
    .bind(input.purchase_price_cents)
    .bind(input.purchase_date.as_deref().filter(|s| !s.is_empty()))
    .bind(input.value_cents)
    .bind(input.storage_location.trim())
    .bind(input.notes.trim())
    .bind(&now)
    .bind(&now)
    .fetch_one(pool)
    .await?;

    get_copy(pool, owner_id, id).await
}

pub async fn update_copy(
    pool: &SqlitePool,
    owner_id: i64,
    copy_id: i64,
    input: CopyIn,
) -> ApiResult<CopyOut> {
    validate_copy(&input)?;

    let now = Utc::now().to_rfc3339();
    let affected = sqlx::query(
        "UPDATE copies
            SET condition = ?, quantity = ?, purchase_price_cents = ?, purchase_date = ?,
                value_cents = ?, storage_location = ?, notes = ?, updated_at = ?
          WHERE id = ? AND owner_id = ? AND is_deleted = 0",
    )
    .bind(&input.condition)
    .bind(input.quantity)
    .bind(input.purchase_price_cents)
    .bind(input.purchase_date.as_deref().filter(|s| !s.is_empty()))
    .bind(input.value_cents)
    .bind(input.storage_location.trim())
    .bind(input.notes.trim())
    .bind(&now)
    .bind(copy_id)
    .bind(owner_id)
    .execute(pool)
    .await?
    .rows_affected();

    if affected == 0 {
        return Err(ServiceError::not_found("copy_not_found", "No such copy."));
    }
    get_copy(pool, owner_id, copy_id).await
}

/// Record a sale. The copy stays in the database and leaves the live worth — the
/// ledger is the point of keeping it.
pub async fn sell_copy(
    pool: &SqlitePool,
    owner_id: i64,
    copy_id: i64,
    input: SellIn,
) -> ApiResult<CopyOut> {
    if input.sold_price_cents < 0 {
        return Err(ServiceError::bad_request(
            "invalid_numbers",
            "A sale price cannot be negative.",
        ));
    }
    let sold_at = input
        .sold_at
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| Utc::now().to_rfc3339());

    let now = Utc::now().to_rfc3339();
    let affected = sqlx::query(
        "UPDATE copies SET sold_at = ?, sold_price_cents = ?, updated_at = ?
          WHERE id = ? AND owner_id = ? AND is_deleted = 0 AND sold_at IS NULL",
    )
    .bind(&sold_at)
    .bind(input.sold_price_cents)
    .bind(&now)
    .bind(copy_id)
    .bind(owner_id)
    .execute(pool)
    .await?
    .rows_affected();

    if affected == 0 {
        // Either it does not exist, or it is already sold. Distinguish so a double
        // tap does not read as "gone".
        let exists: Option<(Option<String>,)> = sqlx::query_as(
            "SELECT sold_at FROM copies WHERE id = ? AND owner_id = ? AND is_deleted = 0",
        )
        .bind(copy_id)
        .bind(owner_id)
        .fetch_optional(pool)
        .await?;
        return Err(match exists {
            Some(_) => ServiceError::conflict("already_sold", "That copy is already sold."),
            None => ServiceError::not_found("copy_not_found", "No such copy."),
        });
    }

    get_copy(pool, owner_id, copy_id).await
}

/// Undo a sale: the copy returns to the live collection.
pub async fn unsell_copy(pool: &SqlitePool, owner_id: i64, copy_id: i64) -> ApiResult<CopyOut> {
    let now = Utc::now().to_rfc3339();
    let affected = sqlx::query(
        "UPDATE copies SET sold_at = NULL, sold_price_cents = NULL, updated_at = ?
          WHERE id = ? AND owner_id = ? AND is_deleted = 0 AND sold_at IS NOT NULL",
    )
    .bind(&now)
    .bind(copy_id)
    .bind(owner_id)
    .execute(pool)
    .await?
    .rows_affected();

    if affected == 0 {
        return Err(ServiceError::conflict(
            "not_sold",
            "That copy is not marked as sold.",
        ));
    }
    get_copy(pool, owner_id, copy_id).await
}

pub async fn delete_copy(pool: &SqlitePool, owner_id: i64, copy_id: i64) -> ApiResult<()> {
    let now = Utc::now().to_rfc3339();
    let affected = sqlx::query(
        "UPDATE copies SET is_deleted = 1, updated_at = ?
          WHERE id = ? AND owner_id = ? AND is_deleted = 0",
    )
    .bind(&now)
    .bind(copy_id)
    .bind(owner_id)
    .execute(pool)
    .await?
    .rows_affected();

    if affected == 0 {
        return Err(ServiceError::not_found("copy_not_found", "No such copy."));
    }
    Ok(())
}
