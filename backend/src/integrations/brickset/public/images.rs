//! Brickset public set-image CDN URL.

pub fn set_image_url(normalized_set_number: &str) -> String {
    format!("https://images.brickset.com/sets/images/{normalized_set_number}.jpg")
}
