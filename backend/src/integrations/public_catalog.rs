//! Public Brickset catalog provider — the keyless fallback.
use super::pacing::Pacer;
use crate::error::ApiResult;
use crate::integrations::CatalogProvider;
use crate::integrations::brickset_page::{SetPage, Source};

/// The public Brickset page, kept as the keyless catalog fallback.
impl CatalogProvider for Source {
    fn id(&self) -> &'static str {
        "brickset-public"
    }

    fn label(&self) -> &'static str {
        "Brickset"
    }

    fn configured(&self) -> bool {
        true
    }

    fn fetch_set(&self, normalized_set_number: &str) -> ApiResult<SetPage> {
        self.fetch_set_page(normalized_set_number)
    }
}

/// The public Brickset page with a shared pacer. Used by the registry so bulk
/// imports cannot burst a keyless install into a 429.
#[derive(Clone)]
pub struct BricksetPublicCatalog {
    source: Source,
    pacer: Pacer,
}

impl BricksetPublicCatalog {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            source: Source::new(base_url),
            pacer: Pacer::new(0),
        }
    }

    pub fn from_env() -> Self {
        Self {
            source: Source::from_env(),
            pacer: Pacer::new(750),
        }
    }
}

impl CatalogProvider for BricksetPublicCatalog {
    fn id(&self) -> &'static str {
        "brickset-public"
    }

    fn label(&self) -> &'static str {
        "Brickset"
    }

    fn configured(&self) -> bool {
        true
    }

    fn fetch_set(&self, normalized_set_number: &str) -> ApiResult<SetPage> {
        self.pacer.wait();
        self.source.fetch_set_page(normalized_set_number)
    }
}
