/** Loose-part domain logic: validation and orchestration.
 *
 * Counted, not catalogued piece by piece — a row is "300 of Brick 2x4 in Light
 * Bluish Gray, worth 3c each". Value is per unit, so a quantity change re-prices
 * the row. Persistence lives in `repositories::parts`.
 */
use chrono::Utc;
use sqlx::SqlitePool;

use crate::error::{ApiResult, ServiceError};
use crate::models::{OwnerId, PartIn, PartOut};
use crate::repositories::parts as repo;

pub async fn list_parts(
    pool: &SqlitePool,
    owner_id: OwnerId,
    search: Option<&str>,
    category: Option<&str>,
) -> ApiResult<Vec<PartOut>> {
    repo::list_parts(pool, owner_id, search, category).await
}

pub async fn get_part(pool: &SqlitePool, owner_id: OwnerId, part_id: i64) -> ApiResult<PartOut> {
    repo::find_part(pool, owner_id, part_id)
        .await?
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

pub async fn create_part(
    pool: &SqlitePool,
    owner_id: OwnerId,
    input: PartIn,
) -> ApiResult<PartOut> {
    validate_part(&input)?;
    let now = Utc::now().to_rfc3339();
    let id = repo::insert_part(pool, owner_id, &input, &now).await?;
    get_part(pool, owner_id, id).await
}

pub async fn update_part(
    pool: &SqlitePool,
    owner_id: OwnerId,
    part_id: i64,
    input: PartIn,
) -> ApiResult<PartOut> {
    validate_part(&input)?;
    let now = Utc::now().to_rfc3339();
    let affected = repo::update_part(pool, owner_id, part_id, &input, &now).await?;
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
    owner_id: OwnerId,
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
    let affected = repo::adjust_part(pool, owner_id, part_id, delta, &now).await?;
    if affected == 0 {
        return Err(ServiceError::not_found("part_not_found", "No such part."));
    }
    get_part(pool, owner_id, part_id).await
}

pub async fn delete_part(pool: &SqlitePool, owner_id: OwnerId, part_id: i64) -> ApiResult<()> {
    let now = Utc::now().to_rfc3339();
    let affected = repo::soft_delete_part(pool, owner_id, part_id, &now).await?;
    if affected == 0 {
        return Err(ServiceError::not_found("part_not_found", "No such part."));
    }
    Ok(())
}
