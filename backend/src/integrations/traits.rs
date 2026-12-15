//! Capability traits every external provider implements.
use crate::error::ApiResult;
use crate::integrations::brickset_page::SetPage;
use crate::integrations::part_csv::PartRecord;
use crate::integrations::price_pages::{Quote, SourceId};

/// Facts about one set. Input is the already-normalised `10305-1` form.
pub trait CatalogProvider: Send + Sync {
    /// Stable lowercase id used in logs.
    fn id(&self) -> &'static str;

    /// Human label for status/logging.
    fn label(&self) -> &'static str {
        self.id()
    }

    /// False when the provider needs credentials that are not configured.
    fn configured(&self) -> bool;

    fn fetch_set(&self, normalized_set_number: &str) -> ApiResult<SetPage>;
}

/// One price source's quote for one set.
pub trait PriceProvider: Send + Sync {
    fn id(&self) -> SourceId;

    fn configured(&self) -> bool {
        true
    }

    fn fetch_quote(&self, normalized_set_number: &str, set_name: &str) -> ApiResult<Quote>;
}

/// One part record. `Ok(None)` means the source knows no such part.
pub trait PartProvider: Send + Sync {
    fn id(&self) -> &'static str;

    fn configured(&self) -> bool;

    fn fetch_part(&self, part_number: &str) -> ApiResult<Option<PartRecord>>;
}
