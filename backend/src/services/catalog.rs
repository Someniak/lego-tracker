//! Applying catalog data onto a kit you are creating or editing.
//!
//! The parsing lives in `crate::catalog` (keyless Brickset page) and the
//! pictures in `crate::images`; this module owns the two rules that are about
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

use crate::catalog::{self, SetPage};
use crate::error::ApiResult;
use crate::images;
use crate::models::{KitIn, KitOut};
use crate::services::kits;

/// Cache key prefix, so a second provider can coexist without collision.
const CACHE_PREFIX: &str = "brickset:";

/// The cache key for one normalised set number. The only place the prefix is
/// written, so a second copy of it cannot drift into a silent cache miss.
fn cache_key(normalized_set_number: &str) -> String {
    format!("{CACHE_PREFIX}{normalized_set_number}")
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

pub async fn status(pool: &SqlitePool) -> ApiResult<CatalogStatus> {
    let cached_sets: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM catalog_cache")
        .fetch_one(pool)
        .await?;
    let (cached_images, cached_image_bytes) = images::stats(pool).await?;
    Ok(CatalogStatus {
        configured: true,
        source: "Brickset",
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
pub async fn lookup(
    pool: &SqlitePool,
    source: &catalog::Source,
    owner_id: i64,
    set_number: &str,
    kit_id: Option<i64>,
    refresh: bool,
) -> ApiResult<ImportedKit> {
    // Validate before anything else: a malformed number must not reach a URL,
    // and must not read as "not configured" or "not found".
    let number = catalog::normalize_set_number(set_number).ok_or_else(|| {
        crate::error::ServiceError::bad_request(
            "invalid_set_number",
            "A set number is letters and digits, like 10305.",
        )
    })?;

    let (page, from_cache) = read_through(pool, source, &number, refresh).await?;

    let existing = match kit_id {
        Some(id) => Some(kits::get_kit(pool, owner_id, id).await?),
        None => None,
    };

    let mut imported = to_import(page, existing);
    imported.from_cache = from_cache;
    Ok(imported)
}

/// Return the cached page, or fetch and store it once. `refresh` is the only
/// path that spends a request on a set we already know.
///
/// Public because `tests/` builds the real router against a temp database and
/// asserts that a price rescan leaves this cache untouched — the isolation the
/// two-cache split exists to provide is exactly what a test has to prove.
pub async fn read_through(
    pool: &SqlitePool,
    source: &catalog::Source,
    number: &str,
    refresh: bool,
) -> ApiResult<(SetPage, bool)> {
    let key = cache_key(number);

    if !refresh {
        let cached: Option<(String,)> =
            sqlx::query_as("SELECT payload FROM catalog_cache WHERE cache_key = ?")
                .bind(&key)
                .fetch_optional(pool)
                .await?;

        if let Some((payload,)) = cached {
            match serde_json::from_str::<SetPage>(&payload) {
                Ok(page) => return Ok((page, true)),
                // A cached row that no longer parses (the struct changed) is
                // worse than no cache: drop it and refetch.
                Err(err) => {
                    tracing::warn!(%number, error = %err, "discarding unreadable catalog row");
                }
            }
        }
    }

    let number_owned = number.to_string();
    let source = source.clone();
    let page = tokio::task::spawn_blocking(move || source.fetch_set_page(&number_owned))
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "catalog task panicked");
            crate::error::ServiceError::Internal("The catalog lookup failed.".into())
        })??;

    let payload = serde_json::to_string(&page).map_err(|err| {
        tracing::error!(error = %err, "could not serialise the catalog page");
        crate::error::ServiceError::Internal("The catalog lookup failed.".into())
    })?;

    sqlx::query(
        "INSERT INTO catalog_cache (cache_key, payload, fetched_at) VALUES (?, ?, ?)
         ON CONFLICT (cache_key) DO UPDATE SET payload = excluded.payload,
                                               fetched_at = excluded.fetched_at",
    )
    .bind(&key)
    .bind(&payload)
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(pool)
    .await?;

    Ok((page, false))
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
    /// Kept for the SPA's existing shape; a set page has no parts breakdown, so
    /// this is the number of *facts* the catalog supplied rather than part lines.
    pub distinct_parts: i64,
    pub category_name: String,
    /// Always empty: the keyless page carries no parts inventory. The form
    /// shows the parts panel only when this is non-empty.
    pub parts: Vec<PartLine>,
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

#[derive(Debug, serde::Serialize)]
pub struct PartLine {
    pub part_number: String,
    pub name: String,
    pub color: String,
    pub quantity: i64,
    pub kind: String,
}

fn to_import(page: SetPage, existing: Option<KitOut>) -> ImportedKit {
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
        distinct_parts: 0,
        category_name: page.theme.clone(),
        parts: Vec::new(),
        from_cache: false,
        suggested_retail_cents: page.retail_price_cents,
        market_value_new_cents: page.value_new_cents,
        market_value_used_cents: page.value_used_cents,
        retail_is_estimate: page.retail_is_estimate,
        image_url: page.image_url,
        fetched_at: chrono::Utc::now().to_rfc3339(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::KitRow;

    fn page() -> SetPage {
        SetPage {
            set_number: "10305-1".into(),
            // Deliberately different from the stored kit's name, so the test
            // proves the catalog's value is the one that lands.
            name: "Lion Knights' Castle".into(),
            theme: "Icons".into(),
            theme_group: "Model making".into(),
            subtheme: "Castle System".into(),
            year_released: Some(2022),
            piece_count: Some(4514),
            minifig_count: Some(22),
            retail_price_cents: Some(39_999),
            retail_currency: "EUR".into(),
            value_new_cents: Some(36_200),
            value_used_cents: Some(38_700),
            retail_is_estimate: false,
            image_url: Some("https://images.brickset.com/sets/images/10305-1.jpg".into()),
        }
    }

    fn stored(retail: i64, notes: &str) -> KitOut {
        KitOut {
            kit: KitRow {
                id: 7,
                set_number: "10305-1".into(),
                name: "my typo".into(),
                theme: "Mine".into(),
                release_year: None,
                piece_count: 0,
                minifig_count: 0,
                retail_price_cents: retail,
                notes: notes.into(),
                created_at: String::new(),
                updated_at: String::new(),
            },
            owned_count: 0,
            owned_pieces: 0,
            owned_value_cents: 0,
            spent_cents: 0,
            condition: String::new(),
        }
    }

    /// The promise the UI makes: a lookup fills in the set's facts and leaves
    /// your money and your notes alone.
    #[test]
    fn editing_keeps_the_collectors_price_and_notes() {
        let imported = to_import(page(), Some(stored(29_999, "Bought at LEGO House")));
        assert_eq!(
            imported.kit.retail_price_cents, 29_999,
            "price must survive"
        );
        assert_eq!(
            imported.kit.notes, "Bought at LEGO House",
            "notes must survive"
        );
        // Everything else comes from the catalog, including fixing a typo.
        assert_eq!(imported.kit.name, "Lion Knights' Castle");
        assert_eq!(imported.kit.piece_count, 4514);
        assert_eq!(imported.kit.release_year, Some(2022));
        // The catalog's own figure is still offered separately.
        assert_eq!(imported.suggested_retail_cents, Some(39_999));
    }

    /// A new kit has nothing to preserve, so the catalog's RRP is offered as a
    /// prefill — otherwise the copy's value would fall back to zero.
    #[test]
    fn a_new_kit_is_offered_the_catalog_price() {
        let imported = to_import(page(), None);
        assert_eq!(imported.kit.retail_price_cents, 39_999);
        assert_eq!(imported.kit.notes, "");
    }

    /// An existing kit with no price recorded may take the catalog's, since
    /// there is nothing to overwrite.
    #[test]
    fn an_existing_kit_with_no_price_may_take_the_catalogs() {
        let imported = to_import(page(), Some(stored(0, "")));
        assert_eq!(imported.kit.retail_price_cents, 39_999);
    }

    #[test]
    fn a_set_with_no_catalog_price_does_not_become_free() {
        let mut source = page();
        source.retail_price_cents = None;
        let imported = to_import(source, None);
        assert_eq!(imported.kit.retail_price_cents, 0);
        assert_eq!(imported.suggested_retail_cents, None);
    }

    /// Theme should be specific enough to group by: "Icons · Castle System"
    /// beats a bare "Icons" when you own several Icons sets.
    #[test]
    fn theme_combines_theme_and_subtheme() {
        assert_eq!(to_import(page(), None).kit.theme, "Icons · Castle System");
        let mut source = page();
        source.subtheme = String::new();
        assert_eq!(to_import(source, None).kit.theme, "Icons");
    }

    #[test]
    fn market_value_and_estimate_flag_reach_the_ui() {
        let mut source = page();
        source.retail_is_estimate = true;
        let imported = to_import(source, None);
        assert_eq!(imported.market_value_new_cents, Some(36_200));
        assert_eq!(imported.market_value_used_cents, Some(38_700));
        assert!(imported.retail_is_estimate);
    }
}
