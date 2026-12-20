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
use crate::state::{RescanOutcome, RescanPermit, RescanTracker};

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
    let (row, _, _) = refresh_tracked(pool, sources, owner_id, set_number, None)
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
    tracker: Option<RescanTracker>,
) -> Result<(PriceRow, Vec<&'static str>, bool), RescanError> {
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
    let needs_intro = kit.retail_price_cents <= 0;
    let (quote, refused) =
        ask_every_source(sources, &normalized, &kit.name, needs_intro, tracker).await?;
    let stored = store_quote(pool, &normalized, &quote).await?;
    if stored.has_new_market {
        let snapshot = crate::models::MarketSnapshot {
            new_cents: stored.quote.sealed_cents,
            used_cents: stored.quote.opened_cents,
            fetched_at: stored.fetched_at.clone(),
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
        Some(&CachedQuote {
            quote: stored.quote,
            fetched_at: stored.fetched_at,
        }),
        chrono::Utc::now(),
    );
    row.refused_sources = refused_sources(
        sources,
        refused.iter().map(|id| (*id, 1usize)).collect::<Vec<_>>(),
    );
    Ok((row, refused, stored.has_new_market))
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
    needs_intro: bool,
    tracker: Option<RescanTracker>,
) -> Result<(Quote, Vec<&'static str>), RescanError> {
    let sources = sources.clone();
    let normalized = normalized.to_string();
    let name = name.to_string();
    tokio::task::spawn_blocking(move || {
        ask_every_source_blocking(&sources, &normalized, &name, needs_intro, tracker.as_ref())
    })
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
    needs_intro: bool,
    tracker: Option<&RescanTracker>,
) -> Result<(Quote, Vec<&'static str>), RescanError> {
    let mut combined = Quote::default();
    let mut first_error: Option<ServiceError> = None;
    let mut answered = 0usize;
    let mut refused: Vec<&'static str> = Vec::new();
    let mut asked: Vec<&'static str> = Vec::new();
    let mut keyed_sealed = false;
    let mut keyed_opened = false;

    let providers: Vec<_> = sources
        .providers()
        .iter()
        .filter(|provider| provider.configured() && provider.supports_prices())
        .collect();
    for provider in providers {
        // Keyed APIs are preferred. Only when they together supply both
        // conditions are public pages skipped; a missing condition may fall
        // back to an explicitly enabled public source.
        if !provider.requires_credentials() && keyed_sealed && keyed_opened {
            continue;
        }
        let source = provider.id();
        asked.push(source);
        // The guard decrements the source's active count on every return path.
        let _source_guard = tracker.map(|tracker| tracker.enter_source(source, provider.label()));
        match provider.fetch_quote(normalized, name) {
            Ok(quote) => {
                answered += 1;
                if provider.requires_credentials() {
                    keyed_sealed |= quote.sealed_cents.is_some();
                    keyed_opened |= quote.opened_cents.is_some();
                }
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

    // A keyed market answer can skip public price pages without leaving the
    // introduction price known. Ask any provider that was not already queried
    // for a standalone RRP, without adding its market quote to the mean.
    if needs_intro && combined.intro_cents.is_none() {
        let providers: Vec<_> = sources
            .providers()
            .iter()
            .filter(|provider| provider.configured() && !asked.contains(&provider.id()))
            .collect();
        for provider in providers {
            let source = provider.id();
            asked.push(source);
            let _source_guard =
                tracker.map(|tracker| tracker.enter_source(source, provider.label()));
            match provider.fetch_retail_price(normalized) {
                Ok(Some(retail)) => {
                    answered += 1;
                    combined.intro_cents = Some(retail.cents);
                    combined.intro_is_estimate = retail.is_estimate;
                    break;
                }
                Ok(None) => {}
                Err(err) => {
                    tracing::debug!(
                        source,
                        %normalized,
                        code = err.code(),
                        "retail-price fallback did not answer"
                    );
                    if !refused.contains(&source) {
                        refused.push(source);
                    }
                    if first_error.is_none() {
                        first_error = Some(err);
                    }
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

/// How many sets a full rescan walks at once.
///
/// Each provider keeps its own pacer, so concurrent set tasks still space
/// requests to that source; this only overlaps work against different APIs and
/// network waits. Twelve is enough to overlap a large collection without
/// exhausting the blocking pool or queueing a burst against a free public page.
const RESCAN_CONCURRENCY: usize = 12;

/// Re-read the catalog page for every set in the collection.
///
/// This is the one operation that spends a request per set, so it is explicit
/// and never triggered by a page load. Sets run with bounded concurrency while
/// each provider's pacer still spaces its own requests, so different APIs and
/// network waits overlap without bursting a single free host.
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
    let sets: Vec<(String, String)> = repo::list_owned_sets(pool, owner_id).await?;

    let total = sets.len() as i64;
    progress.set_total(total);
    let tracker = progress.tracker();
    let mut refreshed = 0i64;
    let mut unpriced = 0i64;
    let mut failed = Vec::new();
    // Which sources refused, and how often. A source that is silently walled off
    // would otherwise look identical to a source that simply had no figure, and
    // the collector would never learn that a mean was taken over fewer figures.
    let mut refused: Vec<(&'static str, usize)> = Vec::new();

    let mut tasks = tokio::task::JoinSet::new();
    let mut next = 0usize;
    while next < sets.len() || !tasks.is_empty() {
        while next < sets.len() && tasks.len() < RESCAN_CONCURRENCY {
            let (number, name) = sets[next].clone();
            tracker.begin_set(&number, &name);
            let pool = pool.clone();
            let sources = sources.clone();
            let task_tracker = tracker.clone();
            tasks.spawn(async move {
                let outcome =
                    refresh_tracked(&pool, &sources, owner_id, &number, Some(task_tracker)).await;
                (number, outcome)
            });
            next += 1;
        }

        let Some(joined) = tasks.join_next().await else {
            break;
        };
        match joined {
            Ok((number, Ok((_row, refused_now, has_new_market)))) => {
                // A set with no fresh market figure is not "refreshed", even if
                // a prior quote is still kept as its latest known price.
                if has_new_market {
                    refreshed += 1;
                    tracker.finish_set(&number, RescanOutcome::Refreshed);
                } else {
                    unpriced += 1;
                    tracker.finish_set(&number, RescanOutcome::Unpriced);
                }
                add_refusals(&mut refused, refused_now);
            }
            Ok((
                number,
                Err(RescanError {
                    error,
                    refused: refused_now,
                }),
            )) => {
                tracing::warn!(set = %number, code = error.code(), "price rescan failed for a set");
                failed.push(RescanFailure {
                    set_number: number.clone(),
                    code: error.code().to_string(),
                    message: error.message(),
                });
                tracker.finish_set(&number, RescanOutcome::Failed);
                add_refusals(&mut refused, refused_now);
            }
            Err(err) => {
                tracing::error!(error = %err, "price rescan task failed");
            }
        }
    }

    failed.sort_by(|left, right| left.set_number.cmp(&right.set_number));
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
