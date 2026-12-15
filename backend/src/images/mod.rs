//! Permanent image cache: stored bytes, one fetch per picture, misses cached.
mod cache;
mod sources;

pub use crate::integrations::rebrickable::public::{COLOURS, colour_id};
pub use cache::{StoredImage, fetch_and_store, get, read, stats};
pub use sources::{
    Kind, Sources, image_key, image_key_for, normalize_image_key, normalize_part_number,
};
