//! BrickOwl provider: public catalog page and optional keyed API.
use std::sync::Arc;

use crate::integrations::traits::Provider;

pub mod keyed;
pub mod public;

pub use keyed::BrickOwlApi;
pub use public::{BrickOwlPublic, bare_set_number, collapse_markup, parse_brickowl, slugify};

pub fn providers() -> Vec<Arc<dyn Provider>> {
    vec![
        Arc::new(public::BrickOwlPublic::from_env()),
        Arc::new(keyed::BrickOwlApi::from_env()),
    ]
}
