//! Rebrickable provider: public CSV/colour/image functionality and the keyed API.
use std::sync::Arc;

use crate::integrations::traits::Provider;

pub mod keyed;
pub mod public;

pub use keyed::Rebrickable;
pub use public::{
    COLOURS, PartRecord, RebrickablePublic, Source, colour_id, inflate, lookup,
    normalize_part_number,
};

pub fn providers() -> Vec<Arc<dyn Provider>> {
    vec![
        Arc::new(public::RebrickablePublic::new()),
        Arc::new(keyed::Rebrickable::from_env()),
    ]
}
