//! Rebrickable provider: public CSV/image functionality and the keyed API.
use std::sync::Arc;

use crate::integrations::traits::Provider;

pub mod keyed;
pub mod public;

pub use keyed::Rebrickable;
pub use public::RebrickablePublic;

pub fn providers() -> Vec<Arc<dyn Provider>> {
    vec![
        Arc::new(public::RebrickablePublic::from_env()),
        Arc::new(keyed::Rebrickable::from_env()),
    ]
}
