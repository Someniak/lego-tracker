//! The single provider interface every external source implements.
//!
//! A provider may supply catalog facts, price quotes, part records, or any
//! combination. Capability flags let each registry ask only the providers that
//! offer the capability it needs; unsupported methods fail loudly if called by
//! mistake rather than pretending to be a configured source.
use crate::error::{ApiResult, ServiceError};
use crate::integrations::model::{ImageKind, PartRecord, Quote, SetPage, SourceId};

pub trait Provider: Send + Sync {
    /// Stable lowercase id used in logs and provider lists.
    fn id(&self) -> &'static str;

    /// Human label for status/logging.
    fn label(&self) -> &'static str {
        self.id()
    }

    /// Lower priority values are preferred; keyed providers register ahead of
    /// the public fallbacks.
    fn priority(&self) -> u8 {
        10
    }

    /// False when the provider needs credentials that are not configured.
    fn configured(&self) -> bool {
        true
    }

    /// True for optional keyed providers (API key/OAuth). Public providers are
    /// keyless and leave this false so discovery can enforce the split.
    fn requires_credentials(&self) -> bool {
        false
    }

    fn supports_catalog(&self) -> bool {
        false
    }

    fn supports_prices(&self) -> bool {
        false
    }

    fn supports_parts(&self) -> bool {
        false
    }

    fn supports_images(&self) -> bool {
        false
    }

    /// True for the keyless bulk parts list (CSV download + lookup), as
    /// distinct from a per-part keyed API (`supports_parts`).
    fn supports_part_list(&self) -> bool {
        false
    }

    /// The stable price-source id for pricing providers.
    fn price_source(&self) -> Option<SourceId> {
        None
    }

    /// Canonical cache key for a raw image request (`10305-1` or `3001:red`).
    /// Only the provider that owns the key namespace returns `Some`.
    fn canonical_image_key(&self, _kind: ImageKind, _raw: &str) -> Option<String> {
        None
    }

    /// Candidate CDN URLs for a canonical image request.
    fn image_urls(&self, _kind: ImageKind, _canonical_key: &str) -> Vec<String> {
        Vec::new()
    }

    /// Facts about one set. Input is the already-normalised `10305-1` form.
    fn fetch_set(&self, _normalized_set_number: &str) -> ApiResult<SetPage> {
        Err(unsupported(self.id(), "catalog"))
    }

    /// One source's quote for one set.
    fn fetch_quote(&self, _normalized_set_number: &str, _set_name: &str) -> ApiResult<Quote> {
        Err(unsupported(self.id(), "price"))
    }

    /// One part record. `Ok(None)` means the source knows no such part.
    fn fetch_part(&self, _part_number: &str) -> ApiResult<Option<PartRecord>> {
        Err(unsupported(self.id(), "parts"))
    }

    /// Stable cache key for the downloaded parts-list body.
    fn part_list_source_key(&self) -> Option<&'static str> {
        None
    }

    /// Download and decompress the keyless parts-list body. Blocking.
    fn fetch_part_list(&self) -> ApiResult<String> {
        Err(unsupported(self.id(), "parts list"))
    }

    /// Find one part in a downloaded parts-list body. Blocking.
    fn lookup_part_list(&self, _body: &str, _part_number: &str) -> Option<PartRecord> {
        None
    }
}

fn unsupported(provider: &str, capability: &str) -> ServiceError {
    ServiceError::domain(
        "provider_unsupported",
        format!("{provider} does not provide {capability} data."),
        axum::http::StatusCode::BAD_GATEWAY,
    )
}
