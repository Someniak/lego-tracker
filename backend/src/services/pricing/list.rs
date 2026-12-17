//! Pricing reads and row assembly.
use sqlx::SqlitePool;

use super::models::{PriceKitRow, PriceList, PriceRow, STALE_AFTER_DAYS, SourceInfo};
use super::rules::{row_from, source_usage, totals_of};
use super::store::cached_quotes;
use crate::error::ApiResult;
use crate::integrations::PriceRegistry;
use crate::integrations::model::normalize_set_number;
use crate::models::OwnerId;
use crate::repositories::pricing as repo;

/// Every listed set, costed at today's market price.
///
/// Reads only, and only from the database: no set page is fetched here even on a
/// cold cache. `refresh` is the one path that spends a request.
pub async fn list(
    pool: &SqlitePool,
    owner_id: OwnerId,
    sources: &PriceRegistry,
) -> ApiResult<PriceList> {
    let kits: Vec<PriceKitRow> = repo::list_price_kits(pool, owner_id).await?;

    // Normalise once, so the cache keys asked for are exactly the ones a
    // rescan would have written (`10305-1`).
    let keys: Vec<Option<String>> = kits
        .iter()
        .map(|kit| normalize_set_number(&kit.set_number))
        .collect();

    let wanted: Vec<String> = keys.iter().flatten().cloned().collect();
    let cached = cached_quotes(pool, &wanted).await?;
    let now = chrono::Utc::now();

    let mut rows: Vec<PriceRow> = kits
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

    // Older cached payloads have no label on their source values. Fill them from
    // the currently discovered providers by dynamic id; a provider that has
    // since been swapped out keeps the raw id as its honest fallback.
    for row in &mut rows {
        for value in row
            .sealed_sources
            .iter_mut()
            .chain(row.opened_sources.iter_mut())
        {
            if value.label.is_empty() {
                if let Some(label) = sources
                    .providers()
                    .iter()
                    .find(|provider| provider.id() == value.source.as_str())
                    .map(|provider| provider.label())
                {
                    value.label = label.to_string();
                }
            }
        }
    }

    let totals = totals_of(&rows);

    // The chain comes from the discovered price providers, in priority order,
    // with the sources that actually contributed figures marked. "primary" is
    // the one that priced the most rows; because every source is asked, several
    // can be primary-ish, so the flag is advisory and `priced_sets` carries the
    // real detail.
    let chain: Vec<&str> = sources
        .providers()
        .iter()
        .filter(|provider| provider.supports_prices())
        .map(|provider| provider.id())
        .collect();
    let usage = source_usage(&rows, &chain);
    let source_infos: Vec<SourceInfo> = sources
        .providers()
        .iter()
        .filter(|provider| provider.configured() && provider.supports_prices())
        .map(|provider| {
            let id = provider.id();
            SourceInfo {
                id,
                label: provider.label(),
                primary: usage.first().map(|(top, _)| top.as_str()) == Some(id),
                priced_sets: usage
                    .iter()
                    .find(|(seen, _)| seen.as_str() == id)
                    .map(|(_, count)| *count as i64)
                    .unwrap_or(0),
            }
        })
        .collect();
    let source = usage
        .first()
        .map(|(id, _)| {
            source_infos
                .iter()
                .find(|source| source.id == id.as_str())
                .map(|source| source.label.to_string())
                .or_else(|| {
                    rows.iter()
                        .flat_map(|row| row.sealed_sources.iter().chain(row.opened_sources.iter()))
                        .find(|value| value.source.as_str() == id.as_str())
                        .map(|value| value.label_text().to_string())
                })
                .unwrap_or_else(|| id.as_str().to_string())
        })
        .unwrap_or_else(|| "none".to_string());

    Ok(PriceList {
        rows,
        source,
        sources: source_infos,
        stale_after_days: STALE_AFTER_DAYS,
        totals,
    })
}
