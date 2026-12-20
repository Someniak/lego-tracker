//! Public Brickset provider: keyless set page, price and image capability.
use std::time::Duration;

use crate::error::{ApiResult, ServiceError};
use crate::integrations::brickset::public::images::set_image_url;
use crate::integrations::brickset::public::model::normalize_set_number;
use crate::integrations::brickset::public::parse::parse_set_page;
use crate::integrations::brickset::public::source::Source;
use crate::integrations::http::get_html;
use crate::integrations::model::{ImageKind, Quote, SetPage};
use crate::integrations::pacing::Pacer;
use crate::integrations::traits::Provider;

pub const PROVIDER_ID: &str = "brickset";
pub const PROVIDER_LABEL: &str = "Brickset";

/// After a 429, stop asking Brickset for a while instead of hammering it for
/// every remaining set in a rescan. Brickset's IP blocks can outlive a minute.
const RATE_LIMIT_COOLDOWN: Duration = Duration::from_secs(15 * 60);

/// The public Brickset page, kept as the keyless catalog/price fallback.
/// Shares one base URL and pacer across every capability it supplies.
#[derive(Clone)]
pub struct BricksetPublic {
    source: Source,
    pacer: Pacer,
    prices_enabled: bool,
}

impl BricksetPublic {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            source: Source::new(base_url),
            pacer: Pacer::new(0),
            prices_enabled: true,
        }
    }

    pub fn from_env() -> Self {
        let api_configured = ["BRICKSET_API_KEY", "BRICKSET_API_KEYS"]
            .iter()
            .any(|var| {
                std::env::var(var)
                    .map(|value| value.split(',').any(|key| !key.trim().is_empty()))
                    .unwrap_or(false)
            });
        let public_prices = std::env::var("BRICKSET_PUBLIC_PRICES")
            .map(|value| {
                matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                )
            })
            .unwrap_or(false);
        // Public Brickset is a fallback, not a bulk feed: request spacing can
        // be made slower without changing correctness, and defaults to 3 s
        // when this opt-in path is used.
        let gap_ms = std::env::var("BRICKSET_PUBLIC_GAP_MS")
            .ok()
            .and_then(|value| value.trim().parse::<u64>().ok())
            .filter(|gap| *gap > 0)
            .unwrap_or(3000);
        Self {
            source: Source::from_env(),
            pacer: Pacer::new(gap_ms),
            prices_enabled: !api_configured || public_prices,
        }
    }

    pub fn with_gap(mut self, gap_ms: u64) -> Self {
        self.pacer = Pacer::new(gap_ms);
        self
    }

    pub fn with_prices(mut self, enabled: bool) -> Self {
        self.prices_enabled = enabled;
        self
    }

    pub fn base_url(&self) -> &str {
        self.source.base_url()
    }

    /// Fetch and parse one set page through the shared pacer.
    pub fn fetch_set_page(&self, set_number: &str) -> ApiResult<SetPage> {
        if !self.pacer.wait() {
            return Err(catalog_rate_limited());
        }
        let result = self.source.fetch_set_page(set_number);
        if matches!(&result, Err(err) if err.code() == "catalog_rate_limited") {
            self.pacer.cooldown(RATE_LIMIT_COOLDOWN);
        }
        result
    }

    /// The same page the kit form's public fallback reads, so the two features
    /// cannot disagree about a set's RRP. Keeps the pricing error codes
    /// (`price_not_found`, etc.) distinct from the catalog lookup's.
    fn ask(&self, normalized: &str) -> ApiResult<Quote> {
        let url = format!("{}/{normalized}", self.source.base_url());
        let body = match get_html(&self.pacer, &url, "text/html,application/xhtml+xml") {
            Ok(body) => body,
            Err(err) => {
                if err.code() == "price_rate_limited" && !self.pacer.cooling_down() {
                    self.pacer.cooldown(RATE_LIMIT_COOLDOWN);
                }
                return Err(err);
            }
        };
        let page = parse_set_page(normalized, &body)?;
        let mut quote = Quote {
            intro_cents: page.retail_price_cents,
            intro_is_estimate: page.retail_is_estimate,
            ..Quote::default()
        };
        quote.add(
            self.id(),
            self.label(),
            page.value_new_cents,
            page.value_used_cents,
        );
        Ok(quote)
    }
}

fn catalog_rate_limited() -> ServiceError {
    ServiceError::domain(
        "catalog_rate_limited",
        "The catalog is rate-limiting lookups. Try again later.",
        axum::http::StatusCode::TOO_MANY_REQUESTS,
    )
}

impl Provider for BricksetPublic {
    fn id(&self) -> &'static str {
        PROVIDER_ID
    }

    fn label(&self) -> &'static str {
        PROVIDER_LABEL
    }

    fn supports_catalog(&self) -> bool {
        true
    }

    fn supports_prices(&self) -> bool {
        self.prices_enabled
    }

    fn supports_images(&self) -> bool {
        true
    }

    fn canonical_image_key(&self, _kind: ImageKind, raw: &str) -> Option<String> {
        normalize_set_number(raw)
    }

    fn image_urls(&self, _kind: ImageKind, canonical_key: &str) -> Vec<String> {
        vec![set_image_url(canonical_key)]
    }

    fn fetch_set(&self, normalized_set_number: &str) -> ApiResult<SetPage> {
        self.fetch_set_page(normalized_set_number)
    }

    fn fetch_quote(&self, normalized_set_number: &str, _set_name: &str) -> ApiResult<Quote> {
        self.ask(normalized_set_number)
    }

    fn fetch_retail_price(
        &self,
        normalized_set_number: &str,
    ) -> ApiResult<Option<crate::integrations::model::RetailPrice>> {
        let page = self.fetch_set_page(normalized_set_number)?;
        Ok(page
            .retail_price_cents
            .map(|cents| crate::integrations::model::RetailPrice {
                cents,
                is_estimate: page.retail_is_estimate,
            }))
    }
}
