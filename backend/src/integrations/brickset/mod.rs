//! Brickset provider: public page functionality and the optional keyed API.
use std::sync::Arc;

use crate::integrations::traits::Provider;

pub mod keyed;
pub mod public;

pub use keyed::BricksetApi;
pub use public::{
    BricksetPublic, BricksetPublicCatalog, Source, normalize_set_number, parse_eur_cents,
    parse_labelled_eur, parse_set_page,
};

/// All Brickset provider instances, in no particular priority order.
pub fn providers() -> Vec<Arc<dyn Provider>> {
    vec![
        Arc::new(public::BricksetPublicCatalog::from_env()),
        Arc::new(public::BricksetPublic::from_env()),
        Arc::new(keyed::BricksetApi::from_env()),
    ]
}
