//! Brickset provider: public set page and optional keyed API.
use std::sync::Arc;

use crate::integrations::settings::ProviderSettings;
use crate::integrations::traits::Provider;

pub mod keyed;
pub mod public;

pub use keyed::BricksetApi;
pub use public::{
    BricksetPublic, Source, normalize_set_number, parse_eur_cents, parse_labelled_eur,
    parse_set_page,
};

/// All Brickset provider instances: the keyless public set page and optional
/// keyed API for catalog facts.
pub fn providers() -> Vec<Arc<dyn Provider>> {
    providers_with(&ProviderSettings::from_env())
}

pub fn providers_with(settings: &ProviderSettings) -> Vec<Arc<dyn Provider>> {
    vec![
        Arc::new(public::BricksetPublic::from_settings(settings)),
        Arc::new(keyed::BricksetApi::from_settings(settings)),
    ]
}
