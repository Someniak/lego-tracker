//! BrickLink provider: public page/image functionality and the optional keyed API.
use std::sync::Arc;

use crate::integrations::traits::Provider;

pub mod keyed;
pub mod public;

pub use keyed::{BrickLink, CACHE_TTL_DAYS, SetInfo, SubsetRow};
pub use public::{BrickLinkPublic, parse_bricklink, set_image_url};

pub fn providers() -> Vec<Arc<dyn Provider>> {
    vec![Arc::new(public::BrickLinkPublic::from_env())]
}
