//! External integrations: one Provider interface, one folder per provider.
//!
//! Each provider folder holds all of its supplied functionality and is split
//! into `public` (keyless pages, CSVs, image CDNs) and `keyed` (optional
//! API-key clients). `traits.rs` defines the single [`Provider`] interface;
//! `registry.rs` discovers providers from the folders, orders them by priority
//! and exposes capability-filtered views; `pacing.rs` owns shared request
//! spacing. Shared static data and provider-neutral wire types live in
//! `colours.rs` and `model.rs`.
pub mod bricklink;
pub mod brickowl;
pub mod brickset;
pub mod colours;
pub mod http;
pub mod model;
mod pacing;
pub mod rebrickable;
mod registry;
mod traits;

pub use bricklink::{BrickLink, BrickLinkPublic, CACHE_TTL_DAYS};
pub use brickowl::BrickOwlPublic;
pub use brickset::{BricksetApi, BricksetPublic};
pub use model::{PartRecord, Quote, SetPage, SourceId, SourceValue};
pub use rebrickable::{Rebrickable, RebrickablePublic};
pub use registry::{CatalogRegistry, PartRegistry, PriceRegistry, Registry, discover_providers};
pub use traits::Provider;
