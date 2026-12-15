//! Catalog domain types and normalisation.

/// The `User-Agent` every outbound fetch uses.
///
/// A browser-ish UA is not deception: these sites serve 429 to the default
/// library UA far more readily than to a browser one, and every fetch here is
/// one GET per thing, ever (the result is cached permanently).
pub const BROWSER_UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 \
                             (KHTML, like Gecko) Chrome/120.0 Safari/537.36";

/// A set as the public page describes it.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SetPage {
    /// Normalised to Brickset's `10305-1` form.
    pub set_number: String,
    pub name: String,
    pub theme: String,
    /// Brickset's coarser grouping ("Model making"), useful when `theme` is thin.
    pub theme_group: String,
    pub subtheme: String,
    pub year_released: Option<i64>,
    pub piece_count: Option<i64>,
    pub minifig_count: Option<i64>,
    /// Retail price at launch, in cents. `None` when the set has no RRP (promos,
    /// gift-with-purchase, and some regional exclusives have none).
    pub retail_price_cents: Option<i64>,
    /// The currency the retail price is in. Brickset lists GBP/USD/EUR; we keep
    /// EUR because the app formats money as EUR.
    pub retail_currency: String,
    /// Current market value, new, in cents.
    pub value_new_cents: Option<i64>,
    /// Current market value, used, in cents.
    pub value_used_cents: Option<i64>,
    /// True when Brickset flags the RRP as "(inflated)" — a retired set whose
    /// "RRP" is an aftermarket estimate rather than a shelf price. Worth
    /// surfacing, because it is not what you paid at the till.
    pub retail_is_estimate: bool,
    /// The image URL the page advertises, so the caller does not have to guess
    /// the CDN pattern. Present only when the page has one.
    pub image_url: Option<String>,
}

/// Normalise user input to Brickset's numbering.
///
/// Brickset identifies a set as `10305-1`; the trailing `-1` is the variant
/// (re-release, regional packaging). A collector types `10305`. Both image CDNs
/// return 404 for the bare form, so this is not cosmetic — it is what makes the
/// lookup work at all.
///
/// `375-2` is left alone: an explicit variant is honoured, not overwritten.
pub fn normalize_set_number(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return None;
    }
    // Reject anything that cannot be a set number before it reaches a URL. The
    // set number is user input and ends up in a path.
    let ok = trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !ok {
        return None;
    }
    if trimmed.contains('-') {
        Some(trimmed.to_string())
    } else {
        Some(format!("{trimmed}-1"))
    }
}
