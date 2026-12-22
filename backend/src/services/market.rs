//! Latest collected market snapshot per set.
//!
//! The app collects market figures from two places: a catalog page lookup and
//! an explicit price rescan. This module picks whichever snapshot is newer and
//! supplies the staleness rule used by collection rows and the kit detail.
use chrono::{DateTime, Utc};
use sqlx::SqlitePool;

use crate::error::ApiResult;
use crate::integrations::model::normalize_set_number;
use crate::models::MarketSnapshot;
use crate::services::{catalog, pricing};

/// Read the newest collected snapshot for a set number from the two caches.
///
/// The catalog cache is the per-set page snapshot; the price cache is only
/// written by an explicit rescan. Whichever has the later `fetched_at` wins, so
/// a rescan is not undone by an older cached catalog page and a fresher catalog
/// lookup is not ignored after a rescan.
pub async fn latest_snapshot(
    pool: &SqlitePool,
    raw_set_number: &str,
) -> ApiResult<Option<MarketSnapshot>> {
    let Some(normalized) = normalize_set_number(raw_set_number) else {
        return Ok(None);
    };

    let catalog_snapshot = match catalog::cached_page(pool, &normalized).await? {
        Some((page, fetched_at))
            if page.value_new_cents.is_some() || page.value_used_cents.is_some() =>
        {
            Some(MarketSnapshot {
                new_cents: page.value_new_cents,
                used_cents: page.value_used_cents,
                fetched_at,
            })
        }
        _ => None,
    };

    let price_snapshot = match pricing::cached_quote(pool, &normalized).await? {
        Some((quote, fetched_at)) if quote.has_market() => Some(MarketSnapshot {
            new_cents: quote.sealed_cents,
            used_cents: quote.opened_cents,
            fetched_at,
        }),
        _ => None,
    };

    Ok(match (catalog_snapshot, price_snapshot) {
        (Some(catalog), Some(prices)) if is_newer(&prices.fetched_at, &catalog.fetched_at) => {
            Some(prices)
        }
        (Some(catalog), _) => Some(catalog),
        (None, prices) => prices,
    })
}

/// True when `candidate` is strictly later than `current`.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (
        DateTime::parse_from_rfc3339(candidate),
        DateTime::parse_from_rfc3339(current),
    ) {
        (Ok(candidate), Ok(current)) => candidate > current,
        // Unparseable timestamps should not crash a read; fall back to the
        // stored strings, which are RFC-3339 for values written by the app.
        _ => candidate > current,
    }
}

/// True when a collected snapshot is older than the shared stale window.
pub fn is_stale(fetched_at: Option<&str>, now: DateTime<Utc>) -> bool {
    fetched_at
        .and_then(|at| DateTime::parse_from_rfc3339(at).ok())
        .map(|at| (now - at.with_timezone(&Utc)).num_days() >= pricing::STALE_AFTER_DAYS)
        // An unreadable timestamp is not evidence of freshness.
        .unwrap_or(false)
}

pub fn is_stale_now(fetched_at: Option<&str>) -> bool {
    is_stale(fetched_at, Utc::now())
}
