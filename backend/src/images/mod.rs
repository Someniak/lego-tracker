//! Permanent image cache: stored bytes, one fetch per picture, misses cached.
mod cache;
mod sources;

pub use cache::{MAX_IMAGE_BYTES, StoredImage, fetch_and_store, get, read, stats};
pub use sources::{Kind, Sources, image_key, image_key_for, normalize_image_key};
