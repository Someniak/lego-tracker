//! Pricing reads and row assembly.
use sqlx::SqlitePool;

use super::models::{PriceKitRow, PriceList, PriceRow, STALE_AFTER_DAYS, SourceInfo};
use super::rules::{row_from, source_usage, totals_of};
use super::store::cached_quotes;
use crate::error::ApiResult;
use crate::integrations::brickset_page as catalog;
use crate::integrations::price_pages::SourceId;
use crate::models::OwnerId;
use crate::repositories::pricing as repo;

/// Every listed set, costed at today's market price.
///
/// Reads only, and only from the database: no set page is fetched here even on a
/// cold cache. `refresh` is the one path that spends a request.
pub async fn list(pool: &SqlitePool, owner_id: OwnerId) -> ApiResult<PriceList> {
    let kits: Vec<PriceKitRow> = repo::list_price_kits(pool, owner_id).await?;

    // Normalise once, so the cache keys asked for are exactly the ones a
    // rescan would have written (`10305-1`).
    let keys: Vec<Option<String>> = kits
        .iter()
        .map(|kit| catalog::normalize_set_number(&kit.set_number))
        .collect();

    let wanted: Vec<String> = keys.iter().flatten().cloned().collect();
    let cached = cached_quotes(pool, &wanted).await?;
    let now = chrono::Utc::now();

    let rows: Vec<PriceRow> = kits
        .into_iter()
        .zip(keys)
        .map(|(kit, number)| match number {
            Some(number) => match cached.get(&number) {
                Some(hit) => row_from(kit, Some(hit), now),
                None => row_from(kit, None, now),
            },
            // A set number that cannot be one has no catalog page and no
            // market price. It must not be queried for either.
            None => row_from(kit, None, now),
        })
        .collect();

    let totals = totals_of(&rows);

    // The chain, in the order it is asked, with the sources that actually
    // contributed figures marked. "primary" is the one that priced the most
    // rows; because every source is now asked, several can be primary-ish, so
    // the flag is advisory and `priced_sets` carries the real detail.
    let usage = source_usage(&rows);
    let sources = [SourceId::Brickset, SourceId::BrickOwl, SourceId::BrickLink]
        .into_iter()
        .map(|id| SourceInfo {
            id: id.as_str(),
            label: id.label(),
            primary: usage.first().map(|(top, _)| *top) == Some(id),
            priced_sets: usage
                .iter()
                .find(|(seen, _)| *seen == id)
                .map(|(_, count)| *count as i64)
                .unwrap_or(0),
        })
        .collect();

    Ok(PriceList {
        rows,
        source: usage.first().map(|(id, _)| id.label()).unwrap_or("none"),
        sources,
        stale_after_days: STALE_AFTER_DAYS,
        totals,
    })
}
