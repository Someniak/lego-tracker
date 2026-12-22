//! BrickLink provider: image CDN and optional keyed price-guide API.
use std::sync::Arc;

use crate::integrations::settings::ProviderSettings;
use crate::integrations::traits::Provider;

pub mod keyed;
pub mod public;

pub use keyed::BrickLinkApi;
pub use public::{BrickLinkPublic, set_image_url};

pub fn providers() -> Vec<Arc<dyn Provider>> {
    providers_with(&ProviderSettings::from_env())
}

pub fn providers_with(settings: &ProviderSettings) -> Vec<Arc<dyn Provider>> {
    vec![
        Arc::new(public::BrickLinkPublic),
        Arc::new(keyed::BrickLinkApi::from_settings(settings)),
    ]
}
