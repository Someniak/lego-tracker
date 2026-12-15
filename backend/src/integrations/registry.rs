//! Provider registries: ordered fallback chains for catalog and parts, and
//! the all-providers collection for price quotes.
use std::sync::Arc;

use crate::error::{ApiResult, ServiceError};
use crate::integrations::brickset_page::SetPage;
use crate::integrations::price_pages::{Quote, SourceId};

use super::{
    BrickLinkPublic, BrickOwlPublic, BricksetApi, BricksetPublic, BricksetPublicCatalog,
    CatalogProvider, PartProvider, PriceProvider, Rebrickable,
};

/// Ordered catalog providers. The first configured provider that answers wins;
/// a failed provider falls through to the next one.
#[derive(Clone)]
pub struct CatalogRegistry {
    providers: Arc<Vec<Arc<dyn CatalogProvider>>>,
}

impl CatalogRegistry {
    pub fn new(providers: Vec<Arc<dyn CatalogProvider>>) -> Self {
        Self {
            providers: Arc::new(providers),
        }
    }

    pub fn empty() -> Self {
        Self::new(Vec::new())
    }

    pub fn providers(&self) -> &[Arc<dyn CatalogProvider>] {
        &self.providers
    }

    /// The first configured provider's human label, for `/api/catalog/status`.
    pub fn source_label(&self) -> &'static str {
        self.providers
            .iter()
            .find(|p| p.configured())
            .map(|p| p.label())
            .unwrap_or("Brickset")
    }

    pub fn configured_names(&self) -> Vec<&'static str> {
        self.providers
            .iter()
            .filter(|p| p.configured())
            .map(|p| p.id())
            .collect()
    }
}

impl CatalogProvider for CatalogRegistry {
    fn id(&self) -> &'static str {
        "catalog-registry"
    }

    fn configured(&self) -> bool {
        true
    }

    fn fetch_set(&self, normalized_set_number: &str) -> ApiResult<SetPage> {
        let mut first_error: Option<ServiceError> = None;
        let mut not_found: Option<ServiceError> = None;

        for provider in self.providers.iter() {
            if !provider.configured() {
                continue;
            }
            match provider.fetch_set(normalized_set_number) {
                Ok(page) => return Ok(page),
                Err(err) => {
                    tracing::debug!(
                        provider = provider.id(),
                        code = err.code(),
                        "catalog provider did not answer"
                    );
                    if err.code() == "set_not_found" {
                        not_found.get_or_insert(err);
                    } else {
                        first_error.get_or_insert(err);
                    }
                }
            }
        }

        if let Some(err) = first_error {
            return Err(err);
        }
        if let Some(err) = not_found {
            return Err(err);
        }
        Err(ServiceError::domain(
            "catalog_unavailable",
            "No catalog provider is configured.",
            axum::http::StatusCode::BAD_GATEWAY,
        ))
    }
}

/// Ordered price providers. Every configured provider is asked; the pricing
/// service combines their quotes into a mean with provenance.
#[derive(Clone)]
pub struct PriceRegistry {
    providers: Arc<Vec<Arc<dyn PriceProvider>>>,
    brickset_base: String,
}

impl PriceRegistry {
    pub fn new(providers: Vec<Arc<dyn PriceProvider>>) -> Self {
        Self {
            providers: Arc::new(providers),
            brickset_base: String::new(),
        }
    }

    fn with_brickset_base(mut self, base: impl Into<String>) -> Self {
        self.brickset_base = base.into();
        self
    }

    /// The normal path: public price pages, pointed at the real sites unless
    /// overridden for local development or tests.
    pub fn from_env() -> Self {
        let brickset = std::env::var("CATALOG_BASE_URL")
            .unwrap_or_else(|_| "https://brickset.com/sets".to_string());
        let brickowl = std::env::var("BRICKOWL_BASE_URL")
            .unwrap_or_else(|_| "https://www.brickowl.com/catalog".to_string());
        let bricklink = std::env::var("BRICKLINK_BASE_URL").unwrap_or_else(|_| {
            "https://www.bricklink.com/v2/catalog/catalogitem.page".to_string()
        });
        let brickset = brickset.trim_end_matches('/').to_string();
        let providers: Vec<Arc<dyn PriceProvider>> = vec![
            // Public pages are paced: a burst of one request per pasted set is
            // exactly what earns a 429 from a free catalog page.
            Arc::new(BricksetPublic::new(brickset.clone()).with_gap(750)),
            Arc::new(BrickOwlPublic::new(brickowl).with_gap(750)),
            Arc::new(BrickLinkPublic::new(bricklink).with_gap(750)),
        ];
        Self::new(providers).with_brickset_base(brickset)
    }

    pub fn new_scraping(
        brickset: impl Into<String>,
        brickowl: impl Into<String>,
        bricklink: impl Into<String>,
    ) -> Self {
        let brickset = brickset.into().trim_end_matches('/').to_string();
        let brickowl = brickowl.into().trim_end_matches('/').to_string();
        let bricklink = bricklink.into().trim_end_matches('/').to_string();
        let providers: Vec<Arc<dyn PriceProvider>> = vec![
            Arc::new(BricksetPublic::new(brickset.clone())),
            Arc::new(BrickOwlPublic::new(brickowl)),
            Arc::new(BrickLinkPublic::new(bricklink)),
        ];
        Self::new(providers).with_brickset_base(brickset)
    }

    /// One server for every source, used by the fake-upstream tests.
    pub fn fixed(base_url: impl Into<String>) -> Self {
        let base = base_url.into();
        Self::new_scraping(base.clone(), base.clone(), base)
    }

    pub fn brickset_base(&self) -> &str {
        &self.brickset_base
    }

    pub fn providers(&self) -> &[Arc<dyn PriceProvider>] {
        &self.providers
    }

    /// The configured provider ids in ask order, for boot logs.
    pub fn configured_names(&self) -> Vec<&'static str> {
        self.providers
            .iter()
            .filter(|p| p.configured())
            .map(|p| p.id().as_str())
            .collect()
    }

    /// Ask one source. Split out so callers that need per-source refusal
    /// reporting (the rescan) can observe each failure separately.
    pub fn ask_one(&self, source: SourceId, set_number: &str, name: &str) -> ApiResult<Quote> {
        let normalized = crate::integrations::brickset_page::normalize_set_number(set_number)
            .ok_or_else(|| {
                ServiceError::bad_request(
                    "invalid_set_number",
                    "A set number is letters and digits, like 10305.",
                )
            })?;
        let provider = self
            .providers
            .iter()
            .find(|p| p.id() == source && p.configured())
            .ok_or_else(|| {
                ServiceError::domain(
                    "price_unavailable",
                    "That price source is not configured.",
                    axum::http::StatusCode::BAD_GATEWAY,
                )
            })?;
        provider.fetch_quote(&normalized, name)
    }

    /// Ask every configured source and return the mean of the figures found.
    pub fn quote(&self, set_number: &str, name: &str) -> ApiResult<Quote> {
        let normalized = crate::integrations::brickset_page::normalize_set_number(set_number)
            .ok_or_else(|| {
                ServiceError::bad_request(
                    "invalid_set_number",
                    "A set number is letters and digits, like 10305.",
                )
            })?;

        let mut first_error: Option<ServiceError> = None;
        let mut answered = 0usize;
        let mut combined = Quote::default();

        for provider in self.providers.iter().filter(|p| p.configured()) {
            match provider.fetch_quote(&normalized, name) {
                Ok(quote) => {
                    answered += 1;
                    combined.absorb(quote);
                }
                Err(err) => {
                    tracing::debug!(
                        source = provider.id().as_str(),
                        %normalized,
                        code = err.code(),
                        "price source did not answer"
                    );
                    if first_error.is_none() {
                        first_error = Some(err);
                    }
                }
            }
        }

        if answered == 0 {
            return Err(first_error.unwrap_or_else(|| {
                ServiceError::domain(
                    "price_unavailable",
                    "No price source could be read for that set.",
                    axum::http::StatusCode::BAD_GATEWAY,
                )
            }));
        }
        Ok(combined)
    }
}

/// Ordered keyed part providers. The keyless CSV remains the fallback in
/// `services::partcatalog` when none is configured or all fail transiently.
#[derive(Clone)]
pub struct PartRegistry {
    providers: Arc<Vec<Arc<dyn PartProvider>>>,
}

impl PartRegistry {
    pub fn new(providers: Vec<Arc<dyn PartProvider>>) -> Self {
        Self {
            providers: Arc::new(providers),
        }
    }

    pub fn empty() -> Self {
        Self::new(Vec::new())
    }

    pub fn first_configured(&self) -> Option<Arc<dyn PartProvider>> {
        self.providers.iter().find(|p| p.configured()).cloned()
    }

    pub fn configured_names(&self) -> Vec<&'static str> {
        self.providers
            .iter()
            .filter(|p| p.configured())
            .map(|p| p.id())
            .collect()
    }
}

/// Every provider the app can use, collected from the environment.
#[derive(Clone)]
pub struct Registry {
    catalog: CatalogRegistry,
    prices: PriceRegistry,
    parts: PartRegistry,
}

impl Registry {
    pub fn new(catalog: CatalogRegistry, prices: PriceRegistry, parts: PartRegistry) -> Self {
        Self {
            catalog,
            prices,
            parts,
        }
    }

    pub fn from_env() -> Self {
        let rebrickable = Rebrickable::from_env();
        let brickset = BricksetApi::from_env();

        // Keyed APIs win when configured; the public Brickset page remains the
        // keyless fallback so a fresh install still has a catalog.
        let catalog = CatalogRegistry::new(vec![
            Arc::new(brickset),
            Arc::new(rebrickable.clone()),
            Arc::new(BricksetPublicCatalog::from_env()),
        ]);
        let parts = PartRegistry::new(vec![Arc::new(rebrickable)]);
        let prices = PriceRegistry::from_env();
        Self::new(catalog, prices, parts)
    }

    /// A registry aimed at one fake upstream, for tests.
    pub fn fixed(base_url: impl Into<String>) -> Self {
        let base = base_url.into();
        Self::new(
            CatalogRegistry::new(vec![Arc::new(BricksetPublicCatalog::new(&base))]),
            PriceRegistry::fixed(&base),
            PartRegistry::empty(),
        )
    }

    pub fn catalog(&self) -> &CatalogRegistry {
        &self.catalog
    }

    pub fn prices(&self) -> &PriceRegistry {
        &self.prices
    }

    pub fn parts(&self) -> &PartRegistry {
        &self.parts
    }
}
