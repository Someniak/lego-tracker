//! Historical price reads for an individual kit page.
use chrono::Utc;
use sqlx::SqlitePool;

use super::models::{KitPriceHistory, PriceHistoryPoint};
use crate::error::ApiResult;
use crate::integrations::model::{Quote, normalize_set_number};
use crate::models::{KitId, OwnerId};
use crate::repositories::pricing as repo;
use crate::services::{kits, market};

/// Return the stored price snapshots for one owned kit, newest first.
///
/// Ownership is checked through `kits::get_kit`, so a missing or another
/// collector's kit answers 404 rather than exposing arbitrary price rows.
pub async fn kit_history(
    pool: &SqlitePool,
    owner_id: OwnerId,
    kit_id: KitId,
) -> ApiResult<KitPriceHistory> {
    let kit = kits::get_kit(pool, owner_id, kit_id).await?;
    let set_number = kit.kit.set_number;
    let Some(normalized) = normalize_set_number(&set_number) else {
        return Ok(KitPriceHistory {
            kit_id: kit_id.get(),
            set_number,
            history: Vec::new(),
        });
    };

    let rows = repo::load_price_history(pool, &normalized).await?;
    let now = Utc::now();
    let mut history = Vec::with_capacity(rows.len());
    for (payload, fetched_at) in rows {
        let Ok(quote) = serde_json::from_str::<Quote>(&payload) else {
            tracing::warn!(%normalized, "discarding unreadable price history row");
            continue;
        };
        if !quote.has_market() {
            continue;
        }
        let market_sources = quote
            .contributing_sources()
            .into_iter()
            .map(|id| id.as_str().to_string())
            .collect();
        history.push(PriceHistoryPoint {
            is_stale: market::is_stale(Some(&fetched_at), now),
            fetched_at,
            intro_cents: quote.intro_cents,
            unopened_cents: quote.sealed_cents,
            opened_cents: quote.opened_cents,
            sealed_sources: quote.sealed_values,
            opened_sources: quote.opened_values,
            market_sources,
            market_listings: quote.listings,
        });
    }

    Ok(KitPriceHistory {
        kit_id: kit_id.get(),
        set_number,
        history,
    })
}
