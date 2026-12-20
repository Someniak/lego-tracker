//! Rebrickable provider: public CDN set images and the keyed API.
use std::sync::Arc;

use crate::integrations::settings::ProviderSettings;
use crate::integrations::traits::Provider;

pub mod keyed;
pub mod public;

pub use keyed::Rebrickable;
pub use public::RebrickablePublic;

pub fn providers() -> Vec<Arc<dyn Provider>> {
    providers_with(&ProviderSettings::from_env())
}

pub fn providers_with(settings: &ProviderSettings) -> Vec<Arc<dyn Provider>> {
    vec![
        Arc::new(public::RebrickablePublic::from_env()),
        Arc::new(keyed::Rebrickable::from_settings(settings)),
    ]
}
