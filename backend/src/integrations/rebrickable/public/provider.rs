//! Rebrickable public endpoints exposed through the generic Provider interface.
use crate::error::ApiResult;
use crate::integrations::model::{ImageKind, PartRecord};
use crate::integrations::rebrickable::public::images::{
    canonical_part_image_key, part_image_urls, set_image_url,
};
use crate::integrations::rebrickable::public::parts::{self, Source};
use crate::integrations::traits::Provider;

#[derive(Clone)]
pub struct RebrickablePublic {
    part_list: Source,
}

impl RebrickablePublic {
    pub fn from_env() -> Self {
        Self {
            part_list: Source::from_env(),
        }
    }

    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            part_list: Source::new(base_url),
        }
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

    fn supports_part_list(&self) -> bool {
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

    fn part_list_source_key(&self) -> Option<&'static str> {
        Some(parts::SOURCE_KEY)
    }

    fn fetch_part_list(&self) -> ApiResult<String> {
        self.part_list.download()
    }

    fn lookup_part_list(&self, body: &str, part_number: &str) -> Option<PartRecord> {
        parts::lookup(body, part_number)
    }
}
