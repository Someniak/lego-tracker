//! Public Brickset functionality: keyless page scraping, parsing and images.
mod catalog;
mod images;
mod model;
mod parse;
mod price;
mod source;

pub use crate::integrations::http::BROWSER_UA;
pub use crate::integrations::model::SetPage;
pub use catalog::BricksetPublicCatalog;
pub use images::set_image_url;
pub use model::normalize_set_number;
pub use parse::{parse_eur_cents, parse_labelled_eur, parse_set_page};
pub use price::BricksetPublic;
pub use source::{Source, fetch_set_page};
