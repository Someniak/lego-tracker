//! Permanent image cache: stored bytes, one fetch per picture, misses cached.
mod cache;
mod colours;
mod sources;

pub use cache::{fetch_and_store, get, read, stats, StoredImage};
pub use colours::{colour_id, COLOURS};
pub use sources::{image_key, normalize_part_number, Kind, Sources};
