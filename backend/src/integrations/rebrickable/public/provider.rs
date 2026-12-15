//! Rebrickable public endpoints exposed through the generic Provider interface.
use crate::integrations::model::ImageKind;
use crate::integrations::rebrickable::public::images::{
    canonical_part_image_key, part_image_urls, set_image_url,
};
use crate::integrations::traits::Provider;

#[derive(Debug, Clone, Copy, Default)]
pub struct RebrickablePublic;

impl RebrickablePublic {
    pub fn new() -> Self {
        Self
    }
}

impl Provider for RebrickablePublic {
    fn id(&self) -> &'static str {
        "rebrickable-public"
    }

    fn label(&self) -> &'static str {
        "Rebrickable"
    }

    fn supports_images(&self) -> bool {
        true
    }

    fn canonical_image_key(&self, kind: ImageKind, raw: &str) -> Option<String> {
        match kind {
            ImageKind::Part => canonical_part_image_key(raw),
            ImageKind::Set => None,
        }
    }

    fn image_urls(&self, kind: ImageKind, canonical_key: &str) -> Vec<String> {
        match kind {
            ImageKind::Set => vec![set_image_url(canonical_key)],
            ImageKind::Part => {
                let (number, colour) = canonical_key.split_once(':').unwrap_or((canonical_key, ""));
                part_image_urls(number, colour)
            }
        }
    }
}
