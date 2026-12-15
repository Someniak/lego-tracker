//! External integrations: one Provider interface, one folder per provider.
//!
//! Each provider folder holds all of its supplied functionality and is split
//! into `public` (keyless public pages, CSVs, colours, image CDNs) and `keyed`
//! (optional API-key clients). `traits.rs` defines the single [`Provider`]
//! interface; `registry.rs` orders providers by capability and `pacing.rs` owns
//! shared request spacing.
pub mod bricklink;
pub mod brickowl;
pub mod brickset;
pub mod http;
pub mod model;
mod pacing;
pub mod rebrickable;
mod registry;
mod traits;

pub use bricklink::{BrickLink, BrickLinkPublic, CACHE_TTL_DAYS};
pub use brickowl::BrickOwlPublic;
pub use brickset::{BricksetApi, BricksetPublic, BricksetPublicCatalog, Source};
pub use model::{PartRecord, Quote, SetPage, SourceId, SourceValue};
pub use rebrickable::Rebrickable;
pub use registry::{CatalogRegistry, PartRegistry, PriceRegistry, Registry, discover_providers};
pub use traits::Provider;

// Backwards-compatible capability names: the single Provider interface replaced
// the three per-capability traits.
pub use traits::Provider as CatalogProvider;
pub use traits::Provider as PartProvider;
pub use traits::Provider as PriceProvider;

// Thin compatibility paths for callers that still import the pre-provider-folder
// layout. New code should use the provider folders directly.
pub use bricklink::keyed as bricklink_api;
pub use brickset::public as brickset_page;
pub use rebrickable::public::parts as part_csv;

/// Compatibility facade for the old price wire/parser module path.
pub mod price_pages {
    pub use super::bricklink::public::parse_bricklink;
    pub use super::brickowl::public::{bare_set_number, collapse_markup, parse_brickowl, slugify};
    pub use super::http::BROWSER_UA;
    pub use super::model::{Quote, SourceId, SourceValue, mean_cents, parse_euro_cents};

    pub type Sources = super::PriceRegistry;
}
