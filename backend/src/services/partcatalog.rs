//! Part names, cached permanently.
//!
//! The wire (downloading and parsing a public parts list) lives behind the
//! generic `Provider` part-list capability; this module is the part that touches
//! the database and decides when a request is worth spending.
//!
//! Two caches, both permanent and both deliberately without a TTL:
//!
//! * the **source body**, downloaded once and kept;
//! * each **resolved part**, keyed by the number the collector typed, with
//!   misses recorded (`found = 0`).
//!
//! So the first lookup for an unknown part costs one download and one scan; the
//! second costs nothing at all, and the app keeps answering part names with no
//! network. That matters because the parts screen is where a collector types
//! most, and a lookup that needs the internet to fill a form field is a lookup
//! that fails on a train.
use std::sync::Arc;

use chrono::Utc;
use sqlx::SqlitePool;

use crate::error::{ApiResult, ServiceError};
use crate::integrations::model::{PartRecord, normalize_part_number};
use crate::integrations::{PartRegistry, Provider};
use crate::repositories::part_catalog as repo;

/// A resolved part, as the SPA receives it.
#[derive(Debug, serde::Serialize)]
pub struct PartLookup {
    pub part_number: String,
    pub name: String,
    pub material: String,
    /// False when the source has no such part. The SPA says "not in the
    /// catalog" rather than showing an empty name.
    pub found: bool,
    /// True when the answer came from the local cache rather than the network.
    pub from_cache: bool,
}

/// Validate and canonicalise a part number before it is locked or looked up.
///
/// Part numbers are case-preserving because the parts-list CSV matches them
/// byte for byte; trimming and validation are still shared with the cache key.
pub fn canonical_part_number(raw: &str) -> ApiResult<String> {
    normalize_part_number(raw).ok_or_else(|| {
        ServiceError::bad_request(
            "invalid_part_number",
            "A part number is letters and digits, like 3001.",
        )
    })
}

/// Canonical single-flight lock key for a part lookup.
pub fn lock_key(raw_part_number: &str) -> ApiResult<String> {
    Ok(format!("part:{}", canonical_part_number(raw_part_number)?))
}

/// Resolve one part number, reading through both caches.
///
/// Kept for the keyless-CSV tests and probes; the HTTP layer uses
/// [`lookup_with_providers`] so a configured keyed provider is tried first.
pub async fn lookup<P: Provider + Clone + 'static>(
    pool: &SqlitePool,
    source: &P,
    part_number: &str,
) -> ApiResult<PartLookup> {
    let providers = PartRegistry::new(vec![Arc::new(source.clone())]);
    lookup_with_providers(pool, &providers, part_number).await
}

/// Resolve one part number using keyed API providers first, then the keyless
/// parts-list fallback discovered from the same registry. A configured provider
/// that fails transiently falls through rather than failing the lookup.
pub async fn lookup_with_providers(
    pool: &SqlitePool,
    providers: &PartRegistry,
    part_number: &str,
) -> ApiResult<PartLookup> {
    let number = canonical_part_number(part_number)?;

    // 1. The per-part cache. This is the path taken for every part after the
    //    first, and for every known miss.
    if let Some(cached) = read_cached(pool, &number).await? {
        return Ok(cached);
    }

    // 2. A keyed API provider, when configured. A definitive "no such part" is
    //    remembered as a miss; a transport/API failure falls through to the CSV.
    if let Some(provider) = providers.first_configured() {
        let provider_id = provider.id();
        let number_owned = number.clone();
        let result = tokio::task::spawn_blocking(move || provider.fetch_part(&number_owned))
            .await
            .map_err(|err| {
                tracing::error!(error = %err, "part provider task panicked");
                ServiceError::Internal("The parts lookup failed.".into())
            })?;
        match result {
            Ok(Some(record)) => {
                store(pool, &number, Some(&record)).await?;
                return Ok(PartLookup {
                    part_number: record.part_number,
                    name: record.name,
                    material: record.material,
                    found: true,
                    from_cache: false,
                });
            }
            Ok(None) => {
                store(pool, &number, None).await?;
                return Ok(PartLookup {
                    part_number: number,
                    name: String::new(),
                    material: String::new(),
                    found: false,
                    from_cache: false,
                });
            }
            Err(err) => {
                tracing::warn!(
                    provider = provider_id,
                    code = err.code(),
                    "keyed part provider failed; trying public parts list"
                );
            }
        }
    }

    // 3. The public source body, from SQLite or downloaded once.
    let source = providers.part_list_provider().ok_or_else(no_parts_list)?;
    let source_key = source.part_list_source_key().ok_or_else(no_parts_list)?;
    let (body, body_from_cache) = read_source(pool, &source, source_key).await?;

    // 4. Parse off the async runtime (the scan is CPU-bound), then remember the
    //    answer, including a miss.
    let number_owned = number.clone();
    let lookup_source = source.clone();
    let record =
        tokio::task::spawn_blocking(move || lookup_source.lookup_part_list(&body, &number_owned))
            .await
            .map_err(|err| {
                tracing::error!(error = %err, "parts lookup task panicked");
                ServiceError::Internal("The parts lookup failed.".into())
            })?;
    store(pool, &number, record.as_ref()).await?;

    Ok(match record {
        Some(record) => PartLookup {
            part_number: record.part_number,
            name: record.name,
            material: record.material,
            found: true,
            from_cache: body_from_cache,
        },
        None => PartLookup {
            part_number: number,
            name: String::new(),
            material: String::new(),
            found: false,
            from_cache: body_from_cache,
        },
    })
}

fn no_parts_list() -> ServiceError {
    ServiceError::domain(
        "parts_catalog_unavailable",
        "No keyless parts list provider is configured.",
        axum::http::StatusCode::BAD_GATEWAY,
    )
}

/// One row of the per-part cache, if we have looked before.
async fn read_cached(pool: &SqlitePool, number: &str) -> ApiResult<Option<PartLookup>> {
    let row = repo::find_cached_part(pool, number).await?;

    Ok(row.map(|(part_number, name, material, found)| PartLookup {
        part_number,
        name,
        material,
        found: found == 1,
        from_cache: true,
    }))
}

/// The parts-list body: from SQLite when we have it, otherwise downloaded once.
///
/// Returns `(body, was_cached)`.
async fn read_source(
    pool: &SqlitePool,
    source: &Arc<dyn Provider>,
    source_key: &str,
) -> ApiResult<(String, bool)> {
    if let Some(body) = repo::load_source_body(pool, source_key).await? {
        // An empty body is worse than no cache: it would answer every lookup
        // with "not found" forever. Treat it as missing and refetch.
        if !body.is_empty() {
            return Ok((body, true));
        }
        tracing::warn!("stored parts list is empty; refetching");
    }

    let source = source.clone();
    let body = tokio::task::spawn_blocking(move || source.fetch_part_list())
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "parts list task panicked");
            ServiceError::Internal("The parts lookup failed.".into())
        })??;

    if body.is_empty() {
        return Err(ServiceError::domain(
            "parts_catalog_bad_response",
            "The parts list came back empty.",
            axum::http::StatusCode::BAD_GATEWAY,
        ));
    }

    repo::save_source_body(pool, source_key, &body, &Utc::now().to_rfc3339()).await?;

    tracing::info!(bytes = body.len(), "cached the parts list");
    Ok((body, false))
}

/// Remember one resolved part — a hit or a miss.
async fn store(pool: &SqlitePool, number: &str, record: Option<&PartRecord>) -> ApiResult<()> {
    let (name, material, found) = match record {
        Some(r) => (r.name.as_str(), r.material.as_str(), true),
        None => ("", "", false),
    };
    repo::save_part(
        pool,
        number,
        name,
        material,
        found,
        &Utc::now().to_rfc3339(),
    )
    .await
}

/// How much of the catalog is cached. For `/api/catalog/status`, so the collector
/// can see the cache growing — and can tell whether a lookup will need a network.
pub async fn stats(pool: &SqlitePool) -> ApiResult<(i64, i64, bool)> {
    repo::stats(pool).await
}
