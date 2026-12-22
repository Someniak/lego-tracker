//! BrickOwl public catalog page and parser.
use crate::error::{ApiResult, ServiceError};
use crate::integrations::http::get_html;
use crate::integrations::model::{Quote, parse_euro_cents};
use crate::integrations::pacing::Pacer;
use crate::integrations::settings::ProviderSettings;
use crate::integrations::traits::Provider;

pub const PROVIDER_ID: &str = "brickowl";
pub const PROVIDER_LABEL: &str = "BrickOwl";

#[derive(Clone)]
pub struct BrickOwlPublic {
    base_url: String,
    pacer: Pacer,
    prices_enabled: bool,
}

const DEFAULT_BASE_URL: &str = "https://www.brickowl.com/catalog";

impl BrickOwlPublic {
    pub fn from_env() -> Self {
        Self::from_settings(&ProviderSettings::from_env())
    }

    pub fn from_settings(settings: &ProviderSettings) -> Self {
        let base = settings
            .brickowl_public_base_url
            .clone()
            .unwrap_or_else(|| DEFAULT_BASE_URL.to_string());
        Self {
            base_url: base.trim_end_matches('/').to_string(),
            pacer: Pacer::new(750),
            prices_enabled: settings.brickowl_api_key.is_empty(),
        }
    }

    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            pacer: Pacer::new(0),
            prices_enabled: true,
        }
    }

    pub fn with_gap(mut self, gap_ms: u64) -> Self {
        self.pacer = Pacer::new(gap_ms);
        self
    }

    /// A public catalog page keyed by `lego-<slug>-set-<number>`.
    ///
    /// It lists individual lots with their condition, so the sealed figure is
    /// the cheapest `New (Sealed)` lot and the opened figure is the cheapest
    /// `New (Complete)` one.
    fn ask(&self, normalized: &str, name: &str) -> ApiResult<Quote> {
        let slug = slugify(name);
        if slug.is_empty() {
            return Err(ServiceError::bad_request(
                "price_no_slug",
                "BrickOwl needs the set's name to build a lookup.",
            ));
        }
        let url = format!(
            "{}/lego-{slug}-set-{}",
            self.base_url,
            bare_set_number(normalized)
        );
        let body = get_html(&self.pacer, &url, "text/html,application/xhtml+xml")?;
        Ok(parse_brickowl(&body))
    }
}

impl Provider for BrickOwlPublic {
    fn id(&self) -> &'static str {
        PROVIDER_ID
    }

    fn label(&self) -> &'static str {
        PROVIDER_LABEL
    }

    fn supports_prices(&self) -> bool {
        self.prices_enabled
    }

    fn fetch_quote(&self, normalized_set_number: &str, set_name: &str) -> ApiResult<Quote> {
        self.ask(normalized_set_number, set_name)
    }
}

/// The set number without Brickset's variant suffix: `10305-1` becomes `10305`.
///
/// BrickOwl keys its catalog on the bare number and answers `…-set-10305-1` with
/// a 404, so the two sources need different forms of the same set. Stripping here
/// rather than at the call site keeps that asymmetry in one place.
pub fn bare_set_number(normalized: &str) -> &str {
    match normalized.split_once('-') {
        Some((base, _)) if !base.is_empty() => base,
        _ => normalized,
    }
}

/// A set name as BrickOwl spells it in a URL: `Lion Knights' Castle` becomes
/// `lion-knights-castle`. Punctuation is dropped, runs of separators collapse.
///
/// This is a path-traversal guard as well — only `[a-z0-9-]` survives.
pub fn slugify(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut last_dash = true; // leading dashes are dropped

    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

/// Parse a BrickOwl catalog page into the cheapest lot per condition.
pub fn parse_brickowl(html: &str) -> Quote {
    let mut sealed: Option<i64> = None;
    let mut opened: Option<i64> = None;
    let mut lots = 0i64;

    // Split on the lot rows rather than parsing HTML: the page is a table and
    // each row's condition and price are adjacent, which is the contract.
    for row in html.split("<tr class=").skip(1) {
        // Only rows that actually are a lot: a store link plus a price.
        if !row.contains("brickowl.com/store/") {
            continue;
        }
        let Some(cents) = first_price_cents(row) else {
            continue;
        };
        lots += 1;

        // The page renders the condition as `New<br/>(Sealed)`, so the label is
        // matched with its markup collapsed. Matching the rendered text would
        // never find a lot, and would report "no prices" for a full page.
        let condition = collapse_markup(row);
        if condition.contains("New (Sealed)") {
            sealed = Some(sealed.map_or(cents, |current| current.min(cents)));
        } else if condition.contains("New (Complete)") {
            opened = Some(opened.map_or(cents, |current| current.min(cents)));
        }
    }

    let mut quote = Quote {
        // BrickOwl publishes no RRP; the introduction price is Brickset's job.
        listings: Some(lots),
        ..Quote::default()
    };
    quote.add(
        PROVIDER_ID,
        PROVIDER_LABEL,
        sealed,
        opened,
    );
    quote
}

/// A fragment's text with its line-break markup turned into a single space, so a
/// label split across two lines reads as one phrase.
pub fn collapse_markup(fragment: &str) -> String {
    let mut out = String::with_capacity(fragment.len());
    let mut rest = fragment;

    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let Some(close) = rest[at..].find('>') else {
            break;
        };
        let tag = &rest[at + 1..at + close];
        // Only the break tags are whitespace; every other tag is transparent, so
        // `<div>New</div>` and `New` read the same.
        if tag.starts_with("br") || tag.starts_with("/br") {
            out.push(' ');
        }
        rest = &rest[at + close + 1..];
    }
    out.push_str(rest);

    // Collapse runs of whitespace, so `New  (Sealed)` matches `New (Sealed)`.
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The first `<span class='price'>€391.82</span>` in a fragment, as cents.
fn first_price_cents(fragment: &str) -> Option<i64> {
    let at = fragment.find("class='price'")?;
    let rest = &fragment[at..];
    let close = rest.find('>')?;
    let after = &rest[close + 1..];
    let end = after.find('<')?;
    parse_euro_cents(&after[..end])
}
