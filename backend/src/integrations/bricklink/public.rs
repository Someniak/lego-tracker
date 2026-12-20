//! BrickLink's public image CDN.
use crate::integrations::traits::Provider;
use crate::integrations::model::ImageKind;

pub const PROVIDER_ID: &str = "bricklink";
pub const PROVIDER_LABEL: &str = "BrickLink";

#[derive(Clone, Copy, Default)]
pub struct BrickLinkPublic;

impl Provider for BrickLinkPublic {
    fn id(&self) -> &'static str {
        PROVIDER_ID
    }

    fn label(&self) -> &'static str {
        PROVIDER_LABEL
    }

    fn supports_prices(&self) -> bool {
        false
    }

    fn supports_images(&self) -> bool {
        true
    }

    fn image_urls(&self, _kind: ImageKind, canonical_key: &str) -> Vec<String> {
        vec![set_image_url(canonical_key)]
    }
}

/// Public set-image CDN URL. BrickLink wants the bare number plus variant `-1`.
pub fn set_image_url(normalized_set_number: &str) -> String {
    let number = normalized_set_number
        .split('-')
        .next()
        .unwrap_or(normalized_set_number);
    format!("https://img.bricklink.com/ItemImage/SN/0/{number}-1.png")
}
