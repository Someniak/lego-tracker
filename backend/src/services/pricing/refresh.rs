//! Explicit price rescans: one set or the whole collection.
use sqlx::SqlitePool;

use super::models::{
    CachedQuote, PriceKitRow, PriceRow, RefusedSource, RescanFailure, RescanReport,
};
use super::rules::row_from;
use super::store::store_quote;
use crate::error::{ApiResult, ServiceError};
use crate::integrations::PriceRegistry as Sources;
use crate::integrations::model::{Quote, normalize_set_number};
use crate::models::OwnerId;
use crate::repositories::pricing as repo;
use crate::state::{RescanOutcome, RescanPermit};

/// Re-ask the price sources for one set and answer the row it now produces.
///
/// The set must already be in the caller's collection. That is not red tape:
/// without it this endpoint would be a general-purpose proxy for hammering the
/// sources with any number a client cared to send.
pub async fn refresh(
    pool: &SqlitePool,
    sources: &Sources,
    owner_id: OwnerId,
    set_number: &str,
) -> ApiResult<PriceRow> {
    let (row, _refused) = refresh_tracked(pool, sources, owner_id, set_number)
        .await
        .map_err(|failure| failure.error)?;
    Ok(row)
}

/// A rescan failure together with every source that refused during it.
///
/// A set where every source refused is recorded under `failed`, but the report
/// must still be able to say which sources were blocked. Carrying the refusals
/// on the error keeps them from being dropped when there is no row to attach
/// them to.
struct RescanError {
    error: ServiceError,
    refused: Vec<&'static str>,
}

impl From<ServiceError> for RescanError {
    fn from(error: ServiceError) -> Self {
        Self {
            error,
            refused: Vec::new(),
        }
    }
}

/// The same rescan, but also saying which sources refused.
///
/// `refresh` answers a row and nothing else, because that is what the endpoint
/// returns. A full run also wants to report a blocked source, and it should not
/// have to ask the sources a second time to find out.
async fn refresh_tracked(
    pool: &SqlitePool,
    sources: &Sources,
    owner_id: OwnerId,
    set_number: &str,
) -> Result<(PriceRow, Vec<&'static str>), RescanError> {
    let normalized = normalize_set_number(set_number).ok_or_else(|| {
        ServiceError::bad_request(
            "invalid_set_number",
            "A set number is letters and digits, like 10305.",
        )
    })?;

    let kit: Option<PriceKitRow> =
        repo::find_price_kit(pool, owner_id, set_number, &normalized).await?;

    let Some(kit) = kit else {
        return Err(ServiceError::not_found(
            "kit_not_found",
            "That set is not in your collection.",
        )
        .into());
    };

    // The name is what some price providers build their URL from, so it has to
    // come from the kit rather than the request.
    let (quote, refused) = ask_every_source(sources, &normalized, &kit.name).await?;
    let fetched_at = store_quote(pool, &normalized, &quote).await?;
    if quote.has_market() {
        let snapshot = crate::models::MarketSnapshot {
            new_cents: quote.sealed_cents,
            used_cents: quote.opened_cents,
            fetched_at: fetched_at.clone(),
        };
        crate::repositories::kits::update_market_snapshot_for_kit(
            pool,
            owner_id,
            crate::models::KitId::new(kit.id),
            &snapshot,
        )
        .await?;
    }

    let mut row = row_from(
        kit,
        Some(&CachedQuote { quote, fetched_at }),
        chrono::Utc::now(),
    );
    row.refused_sources = refused_sources(
        sources,
        refused.iter().map(|id| (*id, 1usize)).collect::<Vec<_>>(),
    );
    Ok((row, refused))
}

/// Ask every source for one set, pausing briefly between them.
///
/// `Sources::quote` is the pure version (used by the probe and the unit tests);
/// this is the one a rescan uses, because a rescan is the path that can actually
/// get the app rate-limited. It also reports which sources refused, so a run can
/// say that a mean was taken over fewer figures than expected.
///
/// The provider calls are blocking (`ureq` + `thread::sleep`), so the whole loop
/// runs on the blocking pool rather than parking a tokio worker mid-handler.
async fn ask_every_source(
    sources: &Sources,
    normalized: &str,
    name: &str,
) -> Result<(Quote, Vec<&'static str>), RescanError> {
    let sources = sources.clone();
    let normalized = normalized.to_string();
    let name = name.to_string();
    tokio::task::spawn_blocking(move || ask_every_source_blocking(&sources, &normalized, &name))
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "price source task panicked");
            RescanError {
                error: ServiceError::Internal("The price lookup failed.".into()),
                refused: Vec::new(),
            }
        })?
}

fn ask_every_source_blocking(
    sources: &Sources,
    normalized: &str,
    name: &str,
) -> Result<(Quote, Vec<&'static str>), RescanError> {
    let mut combined = Quote::default();
    let mut first_error: Option<ServiceError> = None;
    let mut answered = 0usize;
    let mut refused: Vec<&'static str> = Vec::new();

    let providers: Vec<_> = sources
        .providers()
        .iter()
        .filter(|provider| provider.configured() && provider.supports_prices())
        .collect();
    for (index, provider) in providers.into_iter().enumerate() {
        if index > 0 {
            std::thread::sleep(SOURCE_GAP);
        }
        let source = provider.id();
        match provider.fetch_quote(normalized, name) {
            Ok(quote) => {
                answered += 1;
                combined.absorb(quote);
            }
            Err(err) => {
                tracing::debug!(
                    source,
                    %normalized,
                    code = err.code(),
                    "price source did not answer"
                );
                refused.push(source);
                if first_error.is_none() {
                    first_error = Some(err);
                }
            }
        }
    }

    if answered == 0 {
        return Err(RescanError {
            error: first_error.unwrap_or_else(|| {
                ServiceError::domain(
                    "price_unavailable",
                    "No price source could be read for that set.",
                    axum::http::StatusCode::BAD_GATEWAY,
                )
            }),
            refused,
        });
    }
    Ok((combined, refused))
}

/// How long to wait between two sets in a full rescan.
///
/// 400 ms is roughly what a person clicking through the catalog produces. The
/// point is to stay under the rate limiter that answers 429, not to be fast: the
/// run is explicit, and a minute for sixty sets is a fine trade for not having
/// the catalog throttle the app for everyone.
const RESCAN_GAP: std::time::Duration = std::time::Duration::from_millis(400);

/// How long to wait between two **sources** for the same set.
///
/// A mean needs every source asked, which tripled the requests a full rescan
/// makes, and three GETs to the same host in one millisecond is how a free page
/// starts answering 429. A short gap spreads them out without making a rescan of
/// sixty sets take appreciably longer (two extra pauses per set).
const SOURCE_GAP: std::time::Duration = std::time::Duration::from_millis(250);

/// Re-read the catalog page for every set in the collection.
///
/// This is the one operation that spends a request per set, so it is explicit
/// and never triggered by a page load. Requests are sequential with a short gap:
/// the catalog is a free public page, and a parallel burst is how a scraper earns
/// a 429 for everybody.
///
/// A failure is recorded and the run continues. Aborting on the third of sixty
/// sets would leave the collection half-rescanned with no record of where it
/// stopped, which is worse than a complete run with three named failures.
pub async fn refresh_all(
    pool: &SqlitePool,
    sources: &Sources,
    owner_id: OwnerId,
    progress: &RescanPermit,
) -> ApiResult<RescanReport> {
    let numbers: Vec<String> = repo::list_owned_set_numbers(pool, owner_id).await?;

    let total = numbers.len() as i64;
    progress.set_total(total);
    let mut refreshed = 0i64;
    let mut unpriced = 0i64;
    let mut failed = Vec::new();
    // Which sources refused, and how often. A source that is silently walled off
    // would otherwise look identical to a source that simply had no figure, and
    // the collector would never learn that a mean was taken over fewer figures.
    let mut refused: Vec<(&'static str, usize)> = Vec::new();

    for (index, number) in numbers.iter().enumerate() {
        // One gap *between* requests, not after the last: a scan of a single set
        // should not leave the caller waiting for a pause it will never use.
        if index > 0 {
            tokio::time::sleep(RESCAN_GAP).await;
        }

        progress.begin_set(number);
        match refresh_tracked(pool, sources, owner_id, number).await {
            // A row read without error but with no figure is not "refreshed" in
            // the sense the report implies. It is its own outcome.
            Ok((row, refused_now)) => {
                if row.has_price {
                    refreshed += 1;
                    progress.finish_set(RescanOutcome::Refreshed);
                } else {
                    unpriced += 1;
                    progress.finish_set(RescanOutcome::Unpriced);
                }
                add_refusals(&mut refused, refused_now);
            }
            Err(RescanError {
                error,
                refused: refused_now,
            }) => {
                tracing::warn!(set = %number, code = error.code(), "price rescan failed for a set");
                failed.push(RescanFailure {
                    set_number: number.clone(),
                    code: error.code().to_string(),
                    message: error.message(),
                });
                progress.finish_set(RescanOutcome::Failed);
                add_refusals(&mut refused, refused_now);
            }
        }
    }

    Ok(RescanReport {
        refreshed,
        unpriced,
        failed,
        refused: refused_sources(sources, refused),
        total,
    })
}

/// Count each source that refused for one set in the run total.
fn add_refusals(counts: &mut Vec<(&'static str, usize)>, ids: Vec<&'static str>) {
    for id in ids {
        match counts.iter_mut().find(|(seen, _)| *seen == id) {
            Some((_, count)) => *count += 1,
            None => counts.push((id, 1)),
        }
    }
}

/// The sources that refused, as the report shows them.
fn refused_sources(sources: &Sources, counts: Vec<(&'static str, usize)>) -> Vec<RefusedSource> {
    let mut out: Vec<RefusedSource> = counts
        .into_iter()
        .map(|(id, sets)| {
            let label = sources
                .providers()
                .iter()
                .find(|provider| provider.id() == id)
                .map(|provider| provider.label())
                .unwrap_or(id);
            RefusedSource {
                id,
                label,
                sets: sets as i64,
            }
        })
        .collect();
    out.sort_by_key(|entry| entry.id);
    out
}
