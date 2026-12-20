//! BrickEconomy provider: optional keyed price API.
use std::sync::Arc;

use crate::integrations::traits::Provider;

pub mod keyed;
pub mod public;

pub use keyed::BrickEconomyApi;
pub use public::BrickEconomyPublic;

pub fn providers() -> Vec<Arc<dyn Provider>> {
    vec![
        Arc::new(public::BrickEconomyPublic),
        Arc::new(keyed::BrickEconomyApi::from_env()),
    ]
}
