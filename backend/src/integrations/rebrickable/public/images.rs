//! Rebrickable's public set CDN URL.

pub fn set_image_url(normalized_set_number: &str) -> String {
    format!("https://cdn.rebrickable.com/media/sets/{normalized_set_number}.jpg")
}
