//! Price cache persistence orchestration.
use std::collections::HashMap;

use sqlx::SqlitePool;

use super::models::CachedQuote;
use crate::error::{ApiResult, ServiceError};
use crate::integrations::model::Quote;
use crate::repositories::pricing as repo;

/// A quote persisted for a set, and whether it supplied a new market figure.
pub(super) struct StoredQuote {
    /// The quote reads should use: the new one when it has market figures, or
    /// the last known quote when this rescan produced none.
    pub quote: Quote,
    pub fetched_at: String,
    /// True when this run produced fresh market figures for the history cache.
    pub has_new_market: bool,
}

/// Write a quote's latest value and append it to permanent price history.
///
/// `fetched_at` is written by this function and read back, so "as of <date>" is
/// the moment the sources answered rather than the moment the row was shaped.
///
/// A rescan that yields no market figure does not erase the last known quote:
/// if a previous quote carried figures it is kept as the effective latest row,
/// while the new attempt contributes no history entry and reports
/// `has_new_market = false`.
pub(super) async fn store_quote(
    pool: &SqlitePool,
    set_number: &str,
    quote: &Quote,
) -> ApiResult<StoredQuote> {
    let existing = cached_quote(pool, set_number).await?;
    let has_new_market = quote.has_market();
    let previous_has_market = existing
        .as_ref()
        .is_some_and(|(previous, _)| previous.has_market());

    // An empty/intro-only answer must not wipe a previously collected market
    // price. Keep the old latest row and its timestamp for readers and the kit
    // page history; report it as unpriced for this run.
    if !has_new_market && previous_has_market {
        let (previous, fetched_at) = existing.expect("checked above");
        return Ok(StoredQuote {
            quote: previous,
            fetched_at,
            has_new_market: false,
        });
    }

    let fetched_at = chrono::Utc::now().to_rfc3339();
    let payload = serde_json::to_string(quote).map_err(|err| {
        tracing::error!(error = %err, "could not serialise a price quote");
        ServiceError::Internal("The price could not be stored.".into())
    })?;
    let sources = quote
        .contributing_sources()
        .into_iter()
        .map(|id| id.as_str().to_string())
        .collect::<Vec<_>>()
        .join(",");

    // Append only quotes that carry market figures; intro-only or empty
    // attempts are not prices worth preserving in history.
    repo::save_quote(
        pool,
        set_number,
        &sources,
        &payload,
        &fetched_at,
        has_new_market,
    )
    .await?;
    Ok(StoredQuote {
        quote: quote.clone(),
        fetched_at,
        has_new_market,
    })
}

/// One cached quote, if present and readable.
pub(crate) async fn cached_quote(
    pool: &SqlitePool,
    number: &str,
) -> ApiResult<Option<(Quote, String)>> {
    let rows = repo::load_quote_rows(pool, &[number.to_string()]).await?;
    let Some((number, payload, fetched_at)) = rows.into_iter().next() else {
        return Ok(None);
    };
    let Ok(quote) = serde_json::from_str::<Quote>(&payload) else {
        tracing::warn!(%number, "discarding unreadable price row");
        return Ok(None);
    };
    Ok(Some((quote, fetched_at)))
}

/// The cached quotes for the set numbers asked for, parsed into domain quotes.
pub(super) async fn cached_quotes(
    pool: &SqlitePool,
    numbers: &[String],
) -> ApiResult<HashMap<String, CachedQuote>> {
    let rows = repo::load_quote_rows(pool, numbers).await?;
    let mut out = HashMap::with_capacity(rows.len());

    for (number, payload, fetched_at) in rows {
        // A payload that no longer parses (the struct changed) is treated as
        // no quote rather than failing the whole screen.
        let Ok(quote) = serde_json::from_str::<Quote>(&payload) else {
            tracing::warn!(%number, "discarding unreadable price row");
            continue;
        };
        out.insert(number, CachedQuote { quote, fetched_at });
    }
    Ok(out)
}
