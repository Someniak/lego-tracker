//! Public-page price providers.
//!
//! These are the keyless scrapers: Brickset's public set page, BrickOwl's
//! catalog page and BrickLink's public catalog page. They all implement the
//! same [`PriceProvider`] trait as every keyed provider, so the pricing service
//! only sees one source's `Quote` and its refusal.
use std::time::Duration;

use super::PriceProvider;
use super::pacing::Pacer;
use crate::error::{ApiResult, ServiceError};
use crate::integrations::price_pages::{
    BROWSER_UA, Quote, SourceId, bare_set_number, map_transport, parse_bricklink, parse_brickowl,
    slugify,
};

fn get(base_gap: &Pacer, url: &str, accept: &str) -> ApiResult<String> {
    base_gap.wait();
    let response = ureq::get(url)
        .set("User-Agent", BROWSER_UA)
        .set("Accept", accept)
        .set("Accept-Language", "en-GB,en;q=0.9")
        .timeout(Duration::from_secs(20))
        .call()
        .map_err(|err| map_transport(err, url))?;

    // A 200 with an empty body is how BrickLink's price guide refuses a
    // non-browser client. Treating it as "no prices" rather than as HTML to
    // parse keeps the failure legible.
    response.into_string().map_err(|err| {
        tracing::warn!(error = %err, %url, "price source returned unreadable text");
        ServiceError::domain(
            "price_bad_response",
            "A price source returned an unreadable page.",
            axum::http::StatusCode::BAD_GATEWAY,
        )
    })
}

#[derive(Clone)]
pub struct BricksetPublic {
    base_url: String,
    pacer: Pacer,
}

impl BricksetPublic {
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
        let body = get(&self.pacer, &url, "text/html,application/xhtml+xml")?;
        let page = crate::integrations::brickset_page::parse_set_page(normalized, &body)?;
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

impl PriceProvider for BricksetPublic {
    fn id(&self) -> SourceId {
        SourceId::Brickset
    }

    fn fetch_quote(&self, normalized_set_number: &str, _set_name: &str) -> ApiResult<Quote> {
        self.ask(normalized_set_number)
    }
}

#[derive(Clone)]
pub struct BrickOwlPublic {
    base_url: String,
    pacer: Pacer,
}

impl BrickOwlPublic {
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
        let body = get(&self.pacer, &url, "text/html,application/xhtml+xml")?;
        Ok(parse_brickowl(&body))
    }
}

impl PriceProvider for BrickOwlPublic {
    fn id(&self) -> SourceId {
        SourceId::BrickOwl
    }

    fn fetch_quote(&self, normalized_set_number: &str, set_name: &str) -> ApiResult<Quote> {
        self.ask(normalized_set_number, set_name)
    }
}

#[derive(Clone)]
pub struct BrickLinkPublic {
    base_url: String,
    pacer: Pacer,
}

impl BrickLinkPublic {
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
        let body = get(&self.pacer, &url, "text/html,application/xhtml+xml")?;
        Ok(parse_bricklink(&body))
    }
}

impl PriceProvider for BrickLinkPublic {
    fn id(&self) -> SourceId {
        SourceId::BrickLink
    }

    fn fetch_quote(&self, normalized_set_number: &str, _set_name: &str) -> ApiResult<Quote> {
        self.ask(normalized_set_number)
    }
}
