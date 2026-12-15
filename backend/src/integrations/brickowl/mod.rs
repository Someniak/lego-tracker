//! BrickOwl provider: public catalog page and price parser.
use std::sync::Arc;

use crate::integrations::traits::Provider;

pub mod public;

pub use public::{BrickOwlPublic, bare_set_number, collapse_markup, parse_brickowl, slugify};

pub fn providers() -> Vec<Arc<dyn Provider>> {
    vec![Arc::new(public::BrickOwlPublic::from_env())]
}
