//! External integrations: one Provider interface, provider folders discovered
//! automatically.
//!
//! Each provider folder under `src/integrations/<provider>/` holds all of its
//! supplied functionality and exposes `providers()`. `build.rs` scans those
//! folders and generates `provider_folders()`; `registry.rs` consumes it to
//! discover every instance dynamically, so no application module names a
//! provider. `traits.rs` defines the single [`Provider`] interface; provider
//! identity comes from each provider's own `id()`/`label()`.
//!
//! Shared static data and provider-neutral wire types live in
//! `model.rs`; `pacing.rs` owns request spacing.
pub mod http;
pub mod model;
mod pacing;
mod registry;
pub mod settings;
mod traits;

pub use model::{Quote, SetPage, SourceId, SourceValue};
pub use registry::{
    CatalogRegistry, PriceRegistry, Registry, discover_providers, discover_providers_with,
};
pub use settings::{ProviderSettings, parse_public_gap_ms};
pub use traits::Provider;

include!(concat!(env!("OUT_DIR"), "/provider_folders.rs"));
