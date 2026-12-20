//! Applying catalog data onto a kit you are creating or editing.
//!
//! The wire parsing lives behind the discovered `Provider` interface (see
//! `crate::integrations`) and the pictures in `crate::images`; this module owns
//! the two rules that are about
//! *your* collection rather than about the catalog:
//!
//! * what happens to your data when you accept a lookup;
//! * when it is acceptable to go back to the network.
//!
//! The cache is **permanent**. A set's name, piece count and minifigs never
//! change, and the price fields are explicitly a snapshot — so there is no TTL.
//! Re-reading a set you already own costs nothing and works offline. The only
//! way to spend a request is the explicit "refresh" button.
use sqlx::SqlitePool;

use crate::error::{ApiResult, ServiceError};
use crate::images;
use crate::integrations::Provider;
use crate::integrations::model::{SetPage, normalize_set_number};
use crate::models::{KitId, KitIn, KitOut, OwnerId};
use crate::repositories::catalog_cache;
use crate::services::kits;

/// Provider-neutral cache key prefix: every catalog provider shares the same
/// `SetPage` shape and cache table.
const CACHE_PREFIX: &str = "catalog:";

/// The cache key for one normalised set number. The only place the prefix is
/// written, so a second copy of it cannot drift into a silent cache miss.
fn cache_key(normalized_set_number: &str) -> String {
    format!("{CACHE_PREFIX}{normalized_set_number}")
}

/// Validate and canonicalise a set number before it is locked or looked up.
///
/// The cache key is built from this same canonical form, so aliases such as
/// `10305` and `10305-1` share one single-flight lock.
pub fn canonical_set_number(raw: &str) -> ApiResult<String> {
    normalize_set_number(raw).ok_or_else(|| {
        ServiceError::bad_request(
            "invalid_set_number",
            "A set number is letters and digits, like 10305.",
        )
    })
}

/// Canonical single-flight lock key for a catalog set lookup.
pub fn lock_key(raw_set_number: &str) -> ApiResult<String> {
    Ok(format!("catalog:{}", canonical_set_number(raw_set_number)?))
}

/// What the app knows about the catalog, for the UI to decide what to offer.
#[derive(Debug, serde::Serialize)]
pub struct CatalogStatus {
    /// Always true: this integration needs no credentials. Kept so the SPA's
    /// existing shape does not change, and so a future keyed provider can
    /// report honestly.
    pub configured: bool,
    /// Shown in the UI so a collector knows where the numbers come from.
    pub source: &'static str,
    /// How many set pages are cached, and how many bytes of images.
    pub cached_sets: i64,
    pub cached_images: i64,
    pub cached_image_bytes: i64,
}

pub async fn status_from(pool: &SqlitePool, source: &'static str) -> ApiResult<CatalogStatus> {
    let cached_sets = catalog_cache::count_pages(pool).await?;
    let (cached_images, cached_image_bytes) = images::stats(pool).await?;
    Ok(CatalogStatus {
        configured: true,
        source,
        cached_sets,
        cached_images,
        cached_image_bytes,
    })
}

/// Look a set up, preferring the cache.
///
/// `kit_id` is the kit being edited, if any. When present, the result carries
/// this kit's retail price and notes rather than the catalog's — so applying a
/// lookup never silently wipes what you typed.
pub async fn lookup<P: Provider + Clone + 'static>(
    pool: &SqlitePool,
    source: &P,
    owner_id: OwnerId,
    set_number: &str,
    kit_id: Option<KitId>,
    refresh: bool,
) -> ApiResult<ImportedKit> {
    // Validate before anything else: a malformed number must not reach a URL,
    // and must not read as "not configured" or "not found".
    let number = canonical_set_number(set_number)?;

    let (page, from_cache, fetched_at) = read_through_timed(pool, source, &number, refresh).await?;

    // Carry the collected market figures onto any matching kit this owner
    // already has. The repository only replaces older snapshots, so an older
    // cached page cannot overwrite a newer rescan and vice versa.
    if page.value_new_cents.is_some() || page.value_used_cents.is_some() {
        let snapshot = crate::models::MarketSnapshot {
            new_cents: page.value_new_cents,
            used_cents: page.value_used_cents,
            fetched_at: fetched_at.clone(),
        };
        crate::repositories::kits::update_market_snapshot_for_set(
            pool, owner_id, &number, &snapshot,
        )
        .await?;
    }

    let existing = match kit_id {
        Some(id) => Some(kits::get_kit(pool, owner_id, id).await?),
        None => None,
    };

    let mut imported = to_import_at(page, existing, fetched_at);
    imported.from_cache = from_cache;
    Ok(imported)
}

/// Return the cached page, or fetch and store it once. `refresh` is the only
/// path that spends a request on a set we already know.
///
/// Public because `tests/` builds the real router against a temp database and
/// asserts that a price rescan leaves this cache untouched — the isolation the
/// two-cache split exists to provide is exactly what a test has to prove.
pub async fn read_through<P: Provider + Clone + 'static>(
    pool: &SqlitePool,
    source: &P,
    number: &str,
    refresh: bool,
) -> ApiResult<(SetPage, bool)> {
    let (page, from_cache, _fetched_at) = read_through_timed(pool, source, number, refresh).await?;
    Ok((page, from_cache))
}

/// Load the cached catalog page for an already-normalised set number,
/// including the timestamp it was stored at. An unreadable legacy row is
/// treated as absent, so callers refetch rather than trusting garbage.
pub async fn cached_page(
    pool: &SqlitePool,
    normalized_set_number: &str,
) -> ApiResult<Option<(SetPage, String)>> {
    let key = cache_key(normalized_set_number);
    let Some((payload, fetched_at)) = catalog_cache::load_page(pool, &key).await? else {
        return Ok(None);
    };
    match serde_json::from_str::<SetPage>(&payload) {
        Ok(page) => Ok(Some((page, fetched_at))),
        Err(err) => {
            tracing::warn!(%normalized_set_number, error = %err, "discarding unreadable catalog row");
            Ok(None)
        }
    }
}

/// Read through the cache while keeping the stored timestamp, so the caller
/// can report `as of <date>` honestly on cache hits.
async fn read_through_timed<P: Provider + Clone + 'static>(
    pool: &SqlitePool,
    source: &P,
    number: &str,
    refresh: bool,
) -> ApiResult<(SetPage, bool, String)> {
    let key = cache_key(number);

    if !refresh {
        if let Some((page, fetched_at)) = cached_page(pool, number).await? {
            return Ok((page, true, fetched_at));
        }
    }

    let number_owned = number.to_string();
    let source = source.clone();
    let page = tokio::task::spawn_blocking(move || source.fetch_set(&number_owned))
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "catalog task panicked");
            ServiceError::Internal("The catalog lookup failed.".into())
        })??;

    let payload = serde_json::to_string(&page).map_err(|err| {
        tracing::error!(error = %err, "could not serialise the catalog page");
        crate::error::ServiceError::Internal("The catalog lookup failed.".into())
    })?;

    // Use the same timestamp for the stored row and the response, so a live
    // read and an immediate cache hit report the same instant.
    let fetched_at = chrono::Utc::now().to_rfc3339();
    catalog_cache::save_page(pool, &key, &payload, &fetched_at).await?;

    Ok((page, false, fetched_at))
}

/// One kit that could not be refreshed from the catalog.
#[derive(Debug, serde::Serialize)]
pub struct RefreshExistingFailure {
    pub kit_id: i64,
    pub set_number: String,
    pub name: String,
    pub code: String,
    pub message: String,
}

/// Outcome of refreshing every live kit from the catalog.
#[derive(Debug, serde::Serialize)]
pub struct RefreshExistingReport {
    pub total: i64,
    pub updated: i64,
    pub unchanged: i64,
    pub failed: Vec<RefreshExistingFailure>,
}

fn refresh_failure(kit: &KitOut, err: &ServiceError) -> RefreshExistingFailure {
    RefreshExistingFailure {
        kit_id: kit.kit.id,
        set_number: kit.kit.set_number.clone(),
        name: kit.kit.name.clone(),
        code: err.code().to_string(),
        message: err.message().to_string(),
    }
}

/// Outcome of refreshing one kit from the catalog.
#[derive(Debug, serde::Serialize)]
pub struct RefreshKitOut {
    pub changed: bool,
    pub kit: KitOut,
}

/// Re-read catalog data for one existing kit and apply changed facts while
/// preserving recorded retail prices and notes.
async fn refresh_kit_fields<P: Provider + Clone + 'static>(
    pool: &SqlitePool,
    source: &P,
    owner_id: OwnerId,
    kit: &KitOut,
    force_refresh: bool,
) -> ApiResult<bool> {
    let kit_id = KitId::new(kit.kit.id);
    let set_number = kit.kit.set_number.clone();

    let first = lookup(
        pool,
        source,
        owner_id,
        &set_number,
        Some(kit_id),
        force_refresh,
    )
    .await;
    let imported = if force_refresh {
        first?
    } else {
        match first {
            Ok(imported)
                if imported.from_cache
                    && imported.suggested_retail_cents.is_none()
                    && kit.kit.retail_price_cents <= 0 =>
            {
                lookup(pool, source, owner_id, &set_number, Some(kit_id), true).await?
            }
            other => other?,
        }
    };

    let input = KitIn {
        // Never change the stored set number during a catalog refresh.
        set_number,
        name: imported.kit.name,
        theme: imported.kit.theme,
        release_year: imported.kit.release_year,
        piece_count: imported.kit.piece_count,
        minifig_count: imported.kit.minifig_count,
        retail_price_cents: imported.kit.retail_price_cents,
        notes: kit.kit.notes.clone(),
    };
    let changed = input.name != kit.kit.name
        || input.theme != kit.kit.theme
        || input.release_year != kit.kit.release_year
        || input.piece_count != kit.kit.piece_count
        || input.minifig_count != kit.kit.minifig_count
        || input.retail_price_cents != kit.kit.retail_price_cents;

    if !changed {
        return Ok(false);
    }
    kits::update_kit(pool, owner_id, kit_id, input).await?;
    Ok(true)
}

/// Refresh one existing kit's catalog facts and missing retail price.
///
/// Explicit kit-page action, so it always re-reads the catalog instead of
/// trusting a cached answer.
pub async fn refresh_kit<P: Provider + Clone + 'static>(
    pool: &SqlitePool,
    source: &P,
    owner_id: OwnerId,
    kit_id: KitId,
) -> ApiResult<RefreshKitOut> {
    let kit = kits::get_kit(pool, owner_id, kit_id).await?;
    let changed = refresh_kit_fields(pool, source, owner_id, &kit, true).await?;
    let kit = kits::get_kit(pool, owner_id, kit_id).await?;
    Ok(RefreshKitOut { changed, kit })
}

/// Bring every live kit's catalog facts and missing retail price up to date.
///
/// A cached page is used when it has an RRP or the kit already recorded one;
/// only a cached page with no RRP for a kit that still needs it is re-read, so
/// the new public-page fallback can fill the gap without hammering the catalog
/// for sets that are already complete. Collector-entered retail prices and
/// notes are preserved by `to_import_at`.
pub async fn refresh_existing<P: Provider + Clone + 'static>(
    pool: &SqlitePool,
    source: &P,
    owner_id: OwnerId,
) -> ApiResult<RefreshExistingReport> {
    let kits = kits::list_kits(pool, owner_id, None, None, "set").await?;
    let total = kits.len() as i64;
    let mut updated = 0i64;
    let mut unchanged = 0i64;
    let mut failed = Vec::new();

    for kit in kits {
        match refresh_kit_fields(pool, source, owner_id, &kit, false).await {
            Ok(true) => updated += 1,
            Ok(false) => unchanged += 1,
            Err(err) => failed.push(refresh_failure(&kit, &err)),
        }
    }

    Ok(RefreshExistingReport {
        total,
        updated,
        unchanged,
        failed,
    })
}

/// The catalog result shaped as a kit the form can populate.
#[derive(Debug, serde::Serialize)]
pub struct ImportedKit {
    /// Fields matching `KitIn`, ready to prefill the form.
    pub kit: KitIn,
    /// The catalog's own theme, offered when you have none.
    pub suggested_theme: String,
    pub piece_count: i64,
    pub minifig_count: i64,
    /// True when the answer came from the cache rather than a live request.
    pub from_cache: bool,
    /// The catalog's retail price, offered as a suggestion. Never written over
    /// an existing kit's price — see `to_import`.
    pub suggested_retail_cents: Option<i64>,
    /// Current market value, new / used. A hint, not an appraisal.
    pub market_value_new_cents: Option<i64>,
    pub market_value_used_cents: Option<i64>,
    /// True when the catalog's "RRP" is an aftermarket estimate, not a shelf
    /// price. The UI says so rather than presenting it as what you paid.
    pub retail_is_estimate: bool,
    /// Set when the page advertised an image; the SPA can show it immediately.
    pub image_url: Option<String>,
    /// When the catalog was last read, so the UI can say "as of <date>".
    pub fetched_at: String,
}

pub fn to_import(page: SetPage, existing: Option<KitOut>) -> ImportedKit {
    to_import_at(page, existing, chrono::Utc::now().to_rfc3339())
}

fn to_import_at(page: SetPage, existing: Option<KitOut>, fetched_at: String) -> ImportedKit {
    // Editing an existing kit: keep the collector's own retail price and notes.
    // They are the two fields the catalog cannot know — and the retail price is
    // money you actually spent, not a market figure.
    let (retail_price_cents, notes) = match &existing {
        Some(kit) => (kit.kit.retail_price_cents, kit.kit.notes.clone()),
        None => (0, String::new()),
    };

    // A new kit is offered the catalog's RRP, since an empty price field would
    // otherwise make the copy's value fall back to zero. It is still only a
    // prefill: the collector can change it before saving.
    let retail = if retail_price_cents > 0 {
        retail_price_cents
    } else {
        page.retail_price_cents.unwrap_or(0)
    };

    let piece_count = page.piece_count.unwrap_or(0);
    let minifig_count = page.minifig_count.unwrap_or(0);

    // Theme preference: the specific theme ("Icons"), with the subtheme appended
    // when it adds information ("Castle System"). A collector grouping by
    // "Castle" is not served by a bare "Icons".
    let theme = if page.subtheme.is_empty() {
        page.theme.clone()
    } else {
        format!("{} · {}", page.theme, page.subtheme)
    };

    ImportedKit {
        kit: KitIn {
            set_number: page.set_number.clone(),
            name: page.name.clone(),
            theme: theme.clone(),
            release_year: page.year_released,
            piece_count,
            minifig_count,
            retail_price_cents: retail,
            notes,
        },
        suggested_theme: theme,
        piece_count,
        minifig_count,
        from_cache: false,
        suggested_retail_cents: page.retail_price_cents,
        market_value_new_cents: page.value_new_cents,
        market_value_used_cents: page.value_used_cents,
        retail_is_estimate: page.retail_is_estimate,
        image_url: page.image_url,
        fetched_at,
    }
}
