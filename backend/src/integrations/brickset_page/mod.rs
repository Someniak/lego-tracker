//! Public Brickset set-page lookup (the keyless catalog fallback).
//!
//! `model.rs` holds `SetPage` and set-number normalisation, `source.rs` fetches
//! the page, and `parse.rs` turns the `<dt>`/`<dd>` details block into typed
//! fields. Money is parsed into integer cents at the wire edge; missing fields
//! stay `None` rather than becoming zero.
mod model;
mod parse;
mod source;

pub use model::{BROWSER_UA, SetPage, normalize_set_number};
pub use parse::{parse_eur_cents, parse_labelled_eur, parse_set_page};
pub use source::{Source, fetch_set_page};
