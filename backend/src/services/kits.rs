/** Kit domain logic: validation, duplicate checks and orchestration.
 *
 * Persistence lives in `repositories::kits`; handlers stay thin and call these
 * functions.
 */
use chrono::{Datelike, Utc};
use sqlx::SqlitePool;

use crate::error::{ApiResult, ServiceError};
use crate::models::{KitId, KitIn, KitOut, OwnerId};
use crate::repositories::kits as repo;
use crate::services::limits::{MAX_MINIFIG_COUNT, MAX_MONEY_CENTS, MAX_PIECE_COUNT};
use crate::services::market;

fn with_market_status(mut kit: KitOut) -> KitOut {
    kit.market_is_stale = market::is_stale_now(kit.market_fetched_at.as_deref());
    kit
}

/// Kits the user still lists. Soft-deleted kits never appear.
pub async fn list_kits(
    pool: &SqlitePool,
    owner_id: OwnerId,
    search: Option<&str>,
    theme: Option<&str>,
    sort: &str,
) -> ApiResult<Vec<KitOut>> {
    let kits = repo::list_kits(pool, owner_id, search, theme, sort).await?;
    Ok(kits.into_iter().map(with_market_status).collect())
}

pub async fn get_kit(pool: &SqlitePool, owner_id: OwnerId, kit_id: KitId) -> ApiResult<KitOut> {
    repo::find_kit(pool, owner_id, kit_id)
        .await?
        .map(with_market_status)
        .ok_or_else(|| ServiceError::not_found("kit_not_found", "No such kit."))
}

/// Every distinct theme in the user's catalog, for the filter pills.
pub async fn list_themes(pool: &SqlitePool, owner_id: OwnerId) -> ApiResult<Vec<String>> {
    repo::list_themes(pool, owner_id).await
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
    if input.piece_count > MAX_PIECE_COUNT {
        return Err(ServiceError::bad_request(
            "invalid_numbers",
            format!("Piece count cannot exceed {MAX_PIECE_COUNT}."),
        ));
    }
    if input.minifig_count > MAX_MINIFIG_COUNT {
        return Err(ServiceError::bad_request(
            "invalid_numbers",
            format!("Minifig count cannot exceed {MAX_MINIFIG_COUNT}."),
        ));
    }
    if input.retail_price_cents > MAX_MONEY_CENTS {
        return Err(ServiceError::bad_request(
            "invalid_numbers",
            "Retail price is above the allowed maximum.",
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

pub async fn create_kit(pool: &SqlitePool, owner_id: OwnerId, input: KitIn) -> ApiResult<KitOut> {
    validate_kit(&input)?;
    let set_number = validate_set_number(&input.set_number)?;

    // Checked explicitly so the message names the set, instead of the generic
    // "That record already exists." the unique-index backstop would produce.
    if repo::find_listed_id_by_set_number(pool, owner_id, &set_number)
        .await?
        .is_some()
    {
        return Err(ServiceError::conflict(
            "duplicate_set_number",
            format!("Set {set_number} is already in your collection."),
        ));
    }

    let now = Utc::now().to_rfc3339();
    let snapshot = market::latest_snapshot(pool, &set_number).await?;
    let id = repo::insert_kit(pool, owner_id, &input, &set_number, &now, snapshot.as_ref()).await?;
    get_kit(pool, owner_id, id).await
}

pub async fn update_kit(
    pool: &SqlitePool,
    owner_id: OwnerId,
    kit_id: KitId,
    input: KitIn,
) -> ApiResult<KitOut> {
    validate_kit(&input)?;
    let set_number = validate_set_number(&input.set_number)?;

    // A set number may be corrected, but not onto one that is already listed.
    if repo::find_other_id_by_set_number(pool, owner_id, &set_number, kit_id.get())
        .await?
        .is_some()
    {
        return Err(ServiceError::conflict(
            "duplicate_set_number",
            format!("Set {set_number} is already in your collection."),
        ));
    }

    let now = Utc::now().to_rfc3339();
    let affected = repo::update_kit(pool, owner_id, kit_id, &input, &set_number, &now).await?;
    if affected == 0 {
        return Err(ServiceError::not_found("kit_not_found", "No such kit."));
    }
    // A corrected set number may point at a different catalog page. Re-derive
    // the market snapshot from the caches rather than leaving the old set's
    // figures attached to this kit.
    let snapshot = market::latest_snapshot(pool, &set_number).await?;
    repo::replace_market_snapshot_for_kit(pool, owner_id, kit_id, snapshot.as_ref()).await?;
    get_kit(pool, owner_id, kit_id).await
}

/// Soft delete: the row stays, so the sold ledger and any past total remain
/// readable. Copies are not cascaded — they stop counting because their kit is
/// gone from every read.
pub async fn delete_kit(pool: &SqlitePool, owner_id: OwnerId, kit_id: KitId) -> ApiResult<()> {
    let now = Utc::now().to_rfc3339();
    let affected = repo::soft_delete_kit(pool, owner_id, kit_id, &now).await?;
    if affected == 0 {
        return Err(ServiceError::not_found("kit_not_found", "No such kit."));
    }
    Ok(())
}
