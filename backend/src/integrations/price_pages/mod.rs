//! Price wire types and the public source registry.
//!
//! The public price sources are public web pages fetched by the scrapers in
//! `crate::integrations`; wire types and parsers live here. They know nothing
//! about your collection — caching and provenance live in `services::pricing`.
mod parse;
mod quote;

pub(crate) use parse::map_transport;
pub use parse::{
    bare_set_number, collapse_markup, parse_bricklink, parse_brickowl, parse_euro_cents, slugify,
};
pub use quote::{mean_cents, Quote, SourceId, SourceValue, BROWSER_UA};

/// The price providers are assembled in `crate::integrations`; this alias keeps
/// the existing wire API available to probes and tests.
pub type Sources = crate::integrations::PriceRegistry;
