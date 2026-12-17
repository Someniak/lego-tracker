//! BrickLink provider: public price page and image CDN.
use std::sync::Arc;

use crate::integrations::traits::Provider;

pub mod public;

pub use public::{BrickLinkPublic, parse_bricklink, set_image_url};

pub fn providers() -> Vec<Arc<dyn Provider>> {
    vec![Arc::new(public::BrickLinkPublic::from_env())]
}
