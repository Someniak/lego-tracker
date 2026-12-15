//! Permanent image cache: stored bytes, one fetch per picture, misses cached.
mod cache;
mod colours;
mod sources;

pub use cache::{StoredImage, fetch_and_store, get, read, stats};
pub use colours::{COLOURS, colour_id};
pub use sources::{Kind, Sources, image_key, normalize_image_key, normalize_part_number};
