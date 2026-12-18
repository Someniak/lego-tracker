//! Price cache persistence orchestration.
use std::collections::HashMap;

use sqlx::SqlitePool;

use super::models::CachedQuote;
use crate::error::{ApiResult, ServiceError};
use crate::integrations::model::Quote;
use crate::repositories::pricing as repo;

/// Write a quote and its provenance, replacing whatever was there.
///
/// `fetched_at` is written by this function and read back, so "as of <date>" is
/// the moment the sources answered rather than the moment the row was shaped.
pub(super) async fn store_quote(
    pool: &SqlitePool,
    set_number: &str,
    quote: &Quote,
) -> ApiResult<String> {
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

    repo::save_quote(pool, set_number, &sources, &payload, &fetched_at).await?;
    Ok(fetched_at)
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
