//! BrickLink's public catalog page and image CDN.
use crate::error::ApiResult;
use crate::integrations::http::get_html;
use crate::integrations::model::{ImageKind, Quote, parse_euro_cents};
use crate::integrations::pacing::Pacer;
use crate::integrations::traits::Provider;

pub const PROVIDER_ID: &str = "bricklink";
pub const PROVIDER_LABEL: &str = "BrickLink";

#[derive(Clone)]
pub struct BrickLinkPublic {
    base_url: String,
    pacer: Pacer,
}

const DEFAULT_BASE_URL: &str = "https://www.bricklink.com/v2/catalog/catalogitem.page";

impl BrickLinkPublic {
    pub fn from_env() -> Self {
        let base =
            std::env::var("BRICKLINK_BASE_URL").unwrap_or_else(|_| DEFAULT_BASE_URL.to_string());
        Self::new(base).with_gap(750)
    }

    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            pacer: Pacer::new(0),
        }
    }

    pub fn with_gap(mut self, gap_ms: u64) -> Self {
        self.pacer = Pacer::new(gap_ms);
        self
    }

    /// Its public catalog page is real HTML but currently carries no prices
    /// (they arrive by authenticated AJAX), so this reports "no market figures"
    /// rather than pretending.
    fn ask(&self, normalized: &str) -> ApiResult<Quote> {
        let url = format!("{}?S={normalized}", self.base_url);
        let body = get_html(&self.pacer, &url, "text/html,application/xhtml+xml")?;
        Ok(parse_bricklink(&body))
    }
}

impl Provider for BrickLinkPublic {
    fn id(&self) -> &'static str {
        PROVIDER_ID
    }

    fn label(&self) -> &'static str {
        PROVIDER_LABEL
    }

    fn supports_prices(&self) -> bool {
        true
    }

    fn supports_images(&self) -> bool {
        true
    }

    fn image_urls(&self, kind: ImageKind, canonical_key: &str) -> Vec<String> {
        match kind {
            ImageKind::Set => vec![set_image_url(canonical_key)],
            ImageKind::Part => Vec::new(),
        }
    }

    fn fetch_quote(&self, normalized_set_number: &str, _set_name: &str) -> ApiResult<Quote> {
        self.ask(normalized_set_number)
    }
}

/// BrickLink's public catalog page carries no prices in its HTML — they are
/// loaded by JavaScript from an authenticated endpoint. This reports that
/// honestly instead of returning a zero.
///
/// It does look for the price-guide figures in case the page ever starts
/// server-rendering them, which is why it is a parser and not a `return None`.
pub fn parse_bricklink(html: &str) -> Quote {
    let mut sealed = None;
    let mut opened = None;

    // If BrickLink ever server-renders a guide table, it uses these labels.
    for (label, slot) in [("Used", &mut opened), ("New", &mut sealed)] {
        if let Some(cents) = labelled_price_cents(html, label) {
            *slot = Some(cents);
        }
    }

    let mut quote = Quote::default();
    quote.add(PROVIDER_ID, PROVIDER_LABEL, sealed, opened);
    quote
}

/// A price that follows a `New`/`Used` label, if the page carries one.
fn labelled_price_cents(html: &str, label: &str) -> Option<i64> {
    let at = html.find(label)?;
    let rest = &html[at..];
    let end = rest.find("</td>").or_else(|| rest.find("</tr>"))?;
    parse_euro_cents(&rest[..end])
}

/// Public set-image CDN URL. BrickLink wants the bare number plus variant `-1`.
pub fn set_image_url(normalized_set_number: &str) -> String {
    let number = normalized_set_number
        .split('-')
        .next()
        .unwrap_or(normalized_set_number);
    format!("https://img.bricklink.com/ItemImage/SN/0/{number}-1.png")
}
