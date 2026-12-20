//! Provider discovery and capability-filtered registry views.
//!
//! `discover_providers` collects every provider instance from the provider
//! folders, ordered by provider priority. The registry views (`catalog`,
//! `prices`) all share that one discovered list and filter it dynamically by
//! capability flags instead of hard-coding provider names.
use std::sync::{Arc, RwLock};

use crate::error::{ApiResult, ServiceError};
use crate::integrations::model::{Quote, SetPage};
use crate::integrations::settings::ProviderSettings;
use crate::integrations::traits::Provider;

/// Collect every provider exposed by the discovered provider folders and order
/// keyed providers ahead of public fallbacks (stable within each priority).
pub fn discover_providers() -> Vec<Arc<dyn Provider>> {
    discover_from(super::provider_folders())
}

/// Collect providers built from effective settings (environment + in-app
/// settings), so saved credentials can reload without a restart.
pub fn discover_providers_with(settings: &ProviderSettings) -> Vec<Arc<dyn Provider>> {
    discover_from(super::provider_folders_with(settings))
}

fn discover_from(folders: Vec<(&'static str, Vec<Arc<dyn Provider>>)>) -> Vec<Arc<dyn Provider>> {
    let mut providers: Vec<Arc<dyn Provider>> = Vec::new();
    for (_, folder) in folders {
        providers.extend(folder);
    }
    sort_providers(&mut providers);
    providers
}

fn sort_providers(providers: &mut [Arc<dyn Provider>]) {
    providers.sort_by_key(|provider| provider.priority());
}

/// Ordered catalog providers. The first configured provider that answers wins;
/// a failed provider falls through to the next one.
#[derive(Clone)]
pub struct CatalogRegistry {
    providers: Arc<Vec<Arc<dyn Provider>>>,
}

impl CatalogRegistry {
    pub fn new(mut providers: Vec<Arc<dyn Provider>>) -> Self {
        sort_providers(&mut providers);
        Self {
            providers: Arc::new(providers),
        }
    }

    fn from_shared(providers: Arc<Vec<Arc<dyn Provider>>>) -> Self {
        Self { providers }
    }

    pub fn empty() -> Self {
        Self::new(Vec::new())
    }

    pub fn providers(&self) -> &[Arc<dyn Provider>] {
        &self.providers
    }

    /// The first configured catalog provider's human label, for `/api/catalog/status`.
    pub fn source_label(&self) -> &'static str {
        self.providers
            .iter()
            .find(|p| p.configured() && p.supports_catalog())
            .map(|p| p.label())
            .unwrap_or("none")
    }

    pub fn configured_names(&self) -> Vec<&'static str> {
        self.providers
            .iter()
            .filter(|p| p.configured() && p.supports_catalog())
            .map(|p| p.id())
            .collect()
    }
}

impl Provider for CatalogRegistry {
    fn id(&self) -> &'static str {
        "catalog-registry"
    }

    fn supports_catalog(&self) -> bool {
        true
    }

    fn fetch_set(&self, normalized_set_number: &str) -> ApiResult<SetPage> {
        let mut first_error: Option<ServiceError> = None;
        let mut not_found: Option<ServiceError> = None;
        let mut chosen: Option<SetPage> = None;

        for provider in self.providers.iter() {
            if !provider.configured() || !provider.supports_catalog() {
                continue;
            }
            if let Some(page) = chosen.as_mut() {
                if page.retail_price_cents.is_some() {
                    break;
                }
                // The first provider that answered still owns the set facts;
                // a later provider is asked only for a missing RRP, without
                // contributing its market figures to the chosen page.
                match provider.fetch_retail_price(normalized_set_number) {
                    Ok(Some(retail)) => {
                        page.retail_price_cents = Some(retail.cents);
                        page.retail_is_estimate = retail.is_estimate;
                        page.retail_currency = "EUR".to_string();
                        break;
                    }
                    Ok(None) => {}
                    Err(err) => {
                        tracing::debug!(
                            provider = provider.id(),
                            code = err.code(),
                            "catalog retail-price fallback did not answer"
                        );
                    }
                }
                continue;
            }
            match provider.fetch_set(normalized_set_number) {
                Ok(page) => {
                    if page.retail_price_cents.is_some() {
                        return Ok(page);
                    }
                    chosen = Some(page);
                }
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

        if let Some(page) = chosen {
            return Ok(page);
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

/// Ordered price providers. Keyed APIs are asked first; once keyed providers
/// together cover both New and Used, public fallbacks are skipped so the keyed
/// APIs are preferred instead of being averaged with (or hammering) a public
/// page. If a condition is still missing, a configured public fallback may fill
/// it. When no keyed provider supplies a figure, every configured public
/// provider is asked and their quotes are combined into a mean with provenance.
#[derive(Clone)]
pub struct PriceRegistry {
    providers: Arc<Vec<Arc<dyn Provider>>>,
}

impl PriceRegistry {
    pub fn new(mut providers: Vec<Arc<dyn Provider>>) -> Self {
        sort_providers(&mut providers);
        Self {
            providers: Arc::new(providers),
        }
    }

    fn from_shared(providers: Arc<Vec<Arc<dyn Provider>>>) -> Self {
        Self { providers }
    }

    pub fn providers(&self) -> &[Arc<dyn Provider>] {
        &self.providers
    }

    /// The configured price provider ids in ask order, for boot logs.
    pub fn configured_names(&self) -> Vec<&'static str> {
        self.providers
            .iter()
            .filter(|p| p.configured() && p.supports_prices())
            .map(|p| p.id())
            .collect()
    }

    /// Ask one source by its provider id. Split out so callers that need
    /// per-source refusal reporting can observe each failure separately.
    pub fn ask_one(&self, source: &str, set_number: &str, name: &str) -> ApiResult<Quote> {
        let normalized =
            crate::integrations::model::normalize_set_number(set_number).ok_or_else(|| {
                ServiceError::bad_request(
                    "invalid_set_number",
                    "A set number is letters and digits, like 10305.",
                )
            })?;
        let provider = self
            .providers
            .iter()
            .find(|p| p.configured() && p.supports_prices() && p.id() == source)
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
        let normalized =
            crate::integrations::model::normalize_set_number(set_number).ok_or_else(|| {
                ServiceError::bad_request(
                    "invalid_set_number",
                    "A set number is letters and digits, like 10305.",
                )
            })?;

        let mut first_error: Option<ServiceError> = None;
        let mut answered = 0usize;
        let mut keyed_sealed = false;
        let mut keyed_opened = false;
        let mut combined = Quote::default();

        for provider in self
            .providers
            .iter()
            .filter(|p| p.configured() && p.supports_prices())
        {
            if !provider.requires_credentials() && keyed_sealed && keyed_opened {
                continue;
            }
            match provider.fetch_quote(&normalized, name) {
                Ok(quote) => {
                    answered += 1;
                    if provider.requires_credentials() {
                        keyed_sealed |= quote.sealed_cents.is_some();
                        keyed_opened |= quote.opened_cents.is_some();
                    }
                    combined.absorb(quote);
                }
                Err(err) => {
                    tracing::debug!(
                        source = provider.id(),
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

/// Every provider the app can use, discovered from the provider folders and
/// exposed through capability-filtered views.
type ProviderSnapshot = Arc<Vec<Arc<dyn Provider>>>;

#[derive(Clone)]
pub struct Registry {
    providers: Arc<RwLock<ProviderSnapshot>>,
}

impl Registry {
    pub fn new(mut providers: Vec<Arc<dyn Provider>>) -> Self {
        sort_providers(&mut providers);
        Self {
            providers: Arc::new(RwLock::new(Arc::new(providers))),
        }
    }

    pub fn from_env() -> Self {
        Self::new(discover_providers())
    }

    pub fn from_settings(settings: &ProviderSettings) -> Self {
        Self::new(discover_providers_with(settings))
    }

    /// Swap the provider snapshot for every clone of this registry. In-flight
    /// calls keep their snapshot; new lookups use the rebuilt providers.
    pub fn replace(&self, mut providers: Vec<Arc<dyn Provider>>) {
        sort_providers(&mut providers);
        *self
            .providers
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Arc::new(providers);
    }

    fn snapshot(&self) -> Arc<Vec<Arc<dyn Provider>>> {
        self.providers
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn all_providers(&self) -> Arc<Vec<Arc<dyn Provider>>> {
        self.snapshot()
    }

    pub fn catalog(&self) -> CatalogRegistry {
        CatalogRegistry::from_shared(self.snapshot())
    }

    pub fn prices(&self) -> PriceRegistry {
        PriceRegistry::from_shared(self.snapshot())
    }
}
