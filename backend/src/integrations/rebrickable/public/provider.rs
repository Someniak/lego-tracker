//! Rebrickable public endpoints exposed through the generic Provider interface.
use crate::integrations::model::ImageKind;
use crate::integrations::rebrickable::public::images::set_image_url;
use crate::integrations::traits::Provider;

#[derive(Clone, Copy, Default)]
pub struct RebrickablePublic;

impl RebrickablePublic {
    pub fn from_env() -> Self {
        Self
    }
}

impl Provider for RebrickablePublic {
    fn id(&self) -> &'static str {
        "rebrickable"
    }

    fn label(&self) -> &'static str {
        "Rebrickable"
    }

    fn supports_images(&self) -> bool {
        true
    }

    fn image_urls(&self, _kind: ImageKind, canonical_key: &str) -> Vec<String> {
        vec![set_image_url(canonical_key)]
    }
}
