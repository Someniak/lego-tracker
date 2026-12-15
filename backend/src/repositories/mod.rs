//! Persistence layer: SQL queries and row mapping live here.
//!
//! Services own validation, ownership checks and business rules; repositories
//! own the database shape. Every SQL statement in the backend should live in a
//! module under `repositories/`.
/// Escape SQL `LIKE` wildcards so a literal `%` or `_` in a search box matches
/// itself. Queries must pair the pattern with `ESCAPE '\'`.
pub(super) fn escape_like(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

pub mod accounts;
pub mod bricklink_cache;
pub mod catalog_cache;
pub mod copies;
pub mod health;
pub mod images;
pub mod kits;
pub mod part_catalog;
pub mod parts;
pub mod pricing;
pub mod sessions;
pub mod stats;
