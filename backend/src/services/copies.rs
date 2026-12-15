/** Copy domain logic: validation, ownership checks and orchestration.
 *
 * A copy is where money actually lives — purchase price, appraised value, sale
 * price. Kits carry the set's own facts so those are never retyped per box.
 */
use chrono::Utc;
use sqlx::SqlitePool;

use crate::error::{ApiResult, ServiceError};
use crate::models::{CopyIn, CopyOut, SellIn};
use crate::repositories::copies as repo;

/// Conditions the schema accepts. Kept as a list so a typo is a 400 instead of a
/// condition nothing filters on.
pub const CONDITIONS: [&str; 4] = ["sealed", "complete", "built", "incomplete"];

/// Copies of one kit, or every copy the user owns when `kit_id` is None.
/// `include_sold` decides whether the sold ledger rides along.
pub async fn list_copies(
    pool: &SqlitePool,
    owner_id: i64,
    kit_id: Option<i64>,
    include_sold: bool,
    include_removed: bool,
) -> ApiResult<Vec<CopyOut>> {
    repo::list_copies(pool, owner_id, kit_id, include_sold, include_removed).await
}

pub async fn get_copy(pool: &SqlitePool, owner_id: i64, copy_id: i64) -> ApiResult<CopyOut> {
    repo::find_copy(pool, owner_id, copy_id)
        .await?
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
    if !repo::kit_exists(pool, owner_id, kit_id).await? {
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
    let id = repo::insert_copy(pool, owner_id, kit_id, &input, &now).await?;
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
    let affected = repo::update_copy(pool, owner_id, copy_id, &input, &now).await?;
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
    let affected = repo::mark_sold(
        pool,
        owner_id,
        copy_id,
        &sold_at,
        input.sold_price_cents,
        &now,
    )
    .await?;
    if affected == 0 {
        // Either it does not exist, or it is already sold. Distinguish so a double
        // tap does not read as "gone".
        return Err(match repo::find_sold_at(pool, owner_id, copy_id).await? {
            Some(_) => ServiceError::conflict("already_sold", "That copy is already sold."),
            None => ServiceError::not_found("copy_not_found", "No such copy."),
        });
    }

    get_copy(pool, owner_id, copy_id).await
}

/// Undo a sale: the copy returns to the live collection.
pub async fn unsell_copy(pool: &SqlitePool, owner_id: i64, copy_id: i64) -> ApiResult<CopyOut> {
    let now = Utc::now().to_rfc3339();
    let affected = repo::mark_unsold(pool, owner_id, copy_id, &now).await?;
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
    let affected = repo::soft_delete_copy(pool, owner_id, copy_id, &now).await?;
    if affected == 0 {
        return Err(ServiceError::not_found("copy_not_found", "No such copy."));
    }
    Ok(())
}
