//! Public Brickset page as a price source.
use crate::error::ApiResult;
use crate::integrations::brickset::public::parse_set_page;
use crate::integrations::http::get_html;
use crate::integrations::model::{Quote, SourceId};
use crate::integrations::pacing::Pacer;
use crate::integrations::traits::Provider;

#[derive(Clone)]
pub struct BricksetPublic {
    base_url: String,
    pacer: Pacer,
}

const BASE_URL: &str = "https://brickset.com/sets";

impl BricksetPublic {
    pub fn from_env() -> Self {
        let base = std::env::var("CATALOG_BASE_URL").unwrap_or_else(|_| BASE_URL.to_string());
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

    /// The same page the kit form's public fallback reads, so the two features
    /// cannot disagree about a set's RRP.
    fn ask(&self, normalized: &str) -> ApiResult<Quote> {
        let url = format!("{}/{normalized}", self.base_url);
        let body = get_html(&self.pacer, &url, "text/html,application/xhtml+xml")?;
        let page = parse_set_page(normalized, &body)?;
        let mut quote = Quote {
            intro_cents: page.retail_price_cents,
            intro_is_estimate: page.retail_is_estimate,
            ..Quote::default()
        };
        quote.add(
            SourceId::Brickset,
            page.value_new_cents,
            page.value_used_cents,
        );
        Ok(quote)
    }
}

impl Provider for BricksetPublic {
    fn id(&self) -> &'static str {
        "brickset"
    }

    fn label(&self) -> &'static str {
        "Brickset"
    }

    fn supports_prices(&self) -> bool {
        true
    }

    fn price_source(&self) -> Option<SourceId> {
        Some(SourceId::Brickset)
    }

    fn fetch_quote(&self, normalized_set_number: &str, _set_name: &str) -> ApiResult<Quote> {
        self.ask(normalized_set_number)
    }
}
