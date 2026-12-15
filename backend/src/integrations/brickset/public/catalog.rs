//! Public Brickset catalog provider — the keyless fallback.
use crate::error::ApiResult;
use crate::integrations::brickset::public::images::set_image_url;
use crate::integrations::brickset::public::model::normalize_set_number;
use crate::integrations::brickset::public::source::Source;
use crate::integrations::model::{ImageKind, SetPage};
use crate::integrations::pacing::Pacer;
use crate::integrations::traits::Provider;

/// The public Brickset page, kept as the keyless catalog fallback.
impl Provider for Source {
    fn id(&self) -> &'static str {
        "brickset-public"
    }

    fn label(&self) -> &'static str {
        "Brickset"
    }

    fn supports_catalog(&self) -> bool {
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

impl Provider for BricksetPublicCatalog {
    fn id(&self) -> &'static str {
        "brickset-public"
    }

    fn label(&self) -> &'static str {
        "Brickset"
    }

    fn supports_catalog(&self) -> bool {
        true
    }

    fn supports_images(&self) -> bool {
        true
    }

    fn canonical_image_key(&self, kind: ImageKind, raw: &str) -> Option<String> {
        match kind {
            ImageKind::Set => normalize_set_number(raw),
            ImageKind::Part => None,
        }
    }

    fn image_urls(&self, kind: ImageKind, canonical_key: &str) -> Vec<String> {
        match kind {
            ImageKind::Set => vec![set_image_url(canonical_key)],
            ImageKind::Part => Vec::new(),
        }
    }

    fn fetch_set(&self, normalized_set_number: &str) -> ApiResult<SetPage> {
        self.pacer.wait();
        self.source.fetch_set_page(normalized_set_number)
    }
}
