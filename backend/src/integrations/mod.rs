//! External integrations: outbound APIs, public scrapers and wire parsers.
//!
//! Every outside source sits behind one of three capability traits in `traits.rs`
//! (`CatalogProvider`, `PriceProvider`, `PartProvider`). `registry.rs` orders them
//! so configured keyed APIs win and keyless fallbacks still work.
//!
//! - `brickset_api` / `rebrickable_api`: optional keyed API clients.
//! - `price_scrapers` / `public_catalog`: public-page scrapers.
//! - `brickset_page` / `price_pages` / `part_csv`: wire types and parsers.
//! - `bricklink_api`: optional BrickLink client with OAuth signing and cache.
mod pacing;
mod public_catalog;
mod registry;
mod traits;

pub mod bricklink_api;
pub mod brickset_api;
pub mod brickset_page;
pub mod part_csv;
pub mod price_pages;
pub mod price_scrapers;
pub mod rebrickable_api;

pub use brickset_api::BricksetApi;
pub use price_scrapers::{BrickLinkPublic, BrickOwlPublic, BricksetPublic};
pub use public_catalog::BricksetPublicCatalog;
pub use rebrickable_api::Rebrickable;
pub use registry::{CatalogRegistry, PartRegistry, PriceRegistry, Registry};
pub use traits::{CatalogProvider, PartProvider, PriceProvider};
