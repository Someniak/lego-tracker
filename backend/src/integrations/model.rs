//! Provider-neutral wire types returned by every provider implementation.

/// Normalise user input to the app's canonical `10305-1` set numbering.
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

/// Validate a catalog part number before it is used in a lookup.
///
/// Preserves case: Rebrickable's parts list writes `973c26h01pr0391` and
/// `3062b`, and the CSV lookup key matches the file byte for byte. This is not
/// the same as image part numbering, which lowercases for the LDraw CDN.
pub fn normalize_part_number(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return None;
    }
    let ok = trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    ok.then(|| trimmed.to_string())
}

/// Validate a part number for an image CDN URL (LDraw namespace).
///
/// The CDN is case-sensitive and `3062B` is a 404 where `3062b` is not, so this
/// lowercases. It also rejects anything outside URL-safe characters, which
/// doubles as a path-traversal guard.
pub fn normalize_image_part_number(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return None;
    }
    let ok = trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    ok.then(|| trimmed.to_ascii_lowercase())
}

/// A set as a catalog provider describes it.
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
    /// "RRP" is an aftermarket estimate rather than a shelf price.
    pub retail_is_estimate: bool,
    /// The image URL the page advertises, so the caller does not have to guess
    /// the CDN pattern. Present only when the page has one.
    pub image_url: Option<String>,
}

/// One row from a parts provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartRecord {
    /// The part number exactly as the catalog writes it.
    pub part_number: String,
    pub name: String,
    pub material: String,
}

/// What an image request refers to. Providers that host a CDN implement
/// `canonical_image_key` and/or `image_urls` for the kinds they support.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    Set,
    Part,
}

/// A provider-supplied source identifier. The value comes from the provider's
/// dynamic `id()`, so adding or swapping a provider needs no shared enum.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct SourceId(String);

impl SourceId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for SourceId {
    fn from(value: &str) -> Self {
        Self(value.to_string())
    }
}

impl From<String> for SourceId {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl AsRef<str> for SourceId {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl std::fmt::Display for SourceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One source's own figure for one condition, kept so the mean can be shown
/// with its workings rather than as a number that appeared from nowhere.
/// The label travels with the figure because providers identify themselves
/// dynamically; the UI never keeps a hard-coded name table.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SourceValue {
    pub source: SourceId,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    pub cents: i64,
}

impl SourceValue {
    pub fn new(source: impl Into<SourceId>, label: impl Into<String>, cents: i64) -> Self {
        Self {
            source: source.into(),
            label: label.into(),
            cents,
        }
    }

    /// Display name, falling back to the dynamic id for old cached payloads.
    pub fn label_text(&self) -> &str {
        if self.label.is_empty() {
            self.source.as_str()
        } else {
            &self.label
        }
    }
}

/// A market quote for one set, aggregated across every source that answered.
///
/// `sealed_cents` and `opened_cents` are the **mean** of the figures discovered,
/// not one source's figure. `sealed_values` and `opened_values` are those
/// figures, so the UI can say "mean of Brickset €359.00 and BrickOwl €451.83"
/// instead of presenting an average as if it were a quote.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Quote {
    /// Mean of every sealed figure discovered. `None` when no source had one.
    pub sealed_cents: Option<i64>,
    /// Mean of every opened figure discovered.
    pub opened_cents: Option<i64>,
    /// The individual sealed figures behind `sealed_cents`, one per source.
    #[serde(default)]
    pub sealed_values: Vec<SourceValue>,
    /// The individual opened figures behind `opened_cents`.
    #[serde(default)]
    pub opened_values: Vec<SourceValue>,
    /// The launch price, when a source publishes one. Only Brickset does.
    pub intro_cents: Option<i64>,
    /// True when `intro_cents` is an aftermarket estimate rather than a shelf
    /// price — a retired set the source never sold.
    pub intro_is_estimate: bool,
    /// Live listings across every contributing source. `None` is "not stated",
    /// which is not the same as zero.
    pub listings: Option<i64>,
}

impl Quote {
    /// True when this quote carries at least one market figure. A source that
    /// answered with a page but no prices is not a successful quote.
    pub fn has_market(&self) -> bool {
        self.sealed_cents.is_some() || self.opened_cents.is_some()
    }

    /// Record one source's figures and re-derive the means.
    ///
    /// The means are computed here rather than read from a field because they are
    /// derived: a caller that pushed a value and forgot to recompute would leave a
    /// mean that disagrees with its own workings.
    pub fn add(
        &mut self,
        source: impl Into<SourceId>,
        label: impl Into<String>,
        sealed: Option<i64>,
        opened: Option<i64>,
    ) {
        let source = source.into();
        let label = label.into();
        if let Some(cents) = sealed {
            self.sealed_values.push(SourceValue {
                source: source.clone(),
                label: label.clone(),
                cents,
            });
        }
        if let Some(cents) = opened {
            self.opened_values.push(SourceValue {
                source,
                label,
                cents,
            });
        }
        self.recompute();
    }

    /// Merge another source's answer into this one.
    ///
    /// The introduction price is taken from the first source that has one and
    /// never overwritten: Brickset publishes the shelf price, and letting a later
    /// source replace it would turn a real RRP into whatever it guessed.
    pub fn absorb(&mut self, other: Quote) {
        self.sealed_values.extend(other.sealed_values);
        self.opened_values.extend(other.opened_values);
        if self.intro_cents.is_none() {
            self.intro_cents = other.intro_cents;
            self.intro_is_estimate = other.intro_is_estimate;
        }
        if let Some(count) = other.listings {
            self.listings = Some(self.listings.unwrap_or(0) + count);
        }
        self.recompute();
    }

    fn recompute(&mut self) {
        self.sealed_cents = mean_cents(&self.sealed_values);
        self.opened_cents = mean_cents(&self.opened_values);
    }

    /// Every source that contributed a figure, in the order they were asked.
    pub fn contributing_sources(&self) -> Vec<SourceId> {
        let mut out: Vec<SourceId> = Vec::new();
        for value in self.sealed_values.iter().chain(&self.opened_values) {
            if !out.contains(&value.source) {
                out.push(value.source.clone());
            }
        }
        out
    }
}

/// Parse `€391.82` / `€1,234.00` / `€465.00&nbsp;` into integer cents.
///
/// Only the euro figure is meaningful: the app formats money as EUR, and taking
/// a dollar figure would quietly answer a different question.
pub fn parse_euro_cents(text: &str) -> Option<i64> {
    let euro = text.find('€')?;
    let trimmed = text[euro + '€'.len_utf8()..].trim_start();

    let mut whole = String::new();
    let mut frac = String::new();
    let mut seen_dot = false;

    for ch in trimmed.chars() {
        match ch {
            c if c.is_ascii_digit() => {
                if seen_dot {
                    frac.push(c)
                } else {
                    whole.push(c)
                }
            }
            // Thousands separators, as in "€1,092".
            ',' | ' ' | '\u{a0}' if !seen_dot => {}
            '.' if !seen_dot => seen_dot = true,
            _ => break,
        }
    }

    if whole.is_empty() {
        return None;
    }
    // Cents never have three digits, so a three-digit group after the dot is a
    // thousands separator — the EU form. Refused rather than divided by a
    // thousand, which is what reading it as en-GB would silently do.
    if frac.len() > 2 {
        return None;
    }
    let euros: i64 = whole.parse().ok()?;
    let cents: i64 = match frac.len() {
        0 => 0,
        1 => frac.parse::<i64>().ok()? * 10,
        _ => frac[..2].parse().ok()?,
    };
    Some(euros * 100 + cents)
}

/// The rounded mean of some figures, or `None` when there are none.
///
/// Rounded half-up to the cent, so the displayed mean never drifts from the
/// workings shown beside it by a cent of truncation.
pub fn mean_cents(values: &[SourceValue]) -> Option<i64> {
    if values.is_empty() {
        return None;
    }
    let total: i64 = values.iter().map(|v| v.cents).sum();
    let count = values.len() as i64;
    Some((total + count / 2) / count)
}
