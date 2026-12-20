//! Image source URLs and key normalisation tests.
use lego_tracker::images::{Kind, Sources, image_key, normalize_image_key};

#[test]
fn set_image_keys_are_normalised_to_one_cache_row() {
    assert_eq!(image_key(Kind::Set, "10305-1"), "set:10305-1");
    assert_eq!(image_key(Kind::Set, " 10305 "), "set:10305-1");
    assert_eq!(image_key(Kind::Set, "375-2"), "set:375-2");
}

#[test]
fn invalid_image_keys_are_rejected_before_a_url() {
    assert_eq!(
        normalize_image_key(Kind::Set, " 10305 "),
        Some("10305-1".into())
    );
    assert_eq!(normalize_image_key(Kind::Set, "../etc"), None);
    assert_eq!(normalize_image_key(Kind::Set, ""), None);
    assert!(Sources::live().urls(Kind::Set, "../etc").is_empty());
}

#[test]
fn set_image_urls_cover_the_keyless_cdns() {
    let urls = Sources::live().urls(Kind::Set, "10305");
    assert!(!urls.is_empty(), "set images must have candidate URLs");
    assert!(
        urls.iter().all(|url| url.contains("10305-1")),
        "URLs must use the normalised set number: {urls:?}"
    );
    assert!(
        urls.iter()
            .any(|url| url.starts_with("https://img.bricklink.com/")),
        "BrickLink stays as the image CDN fallback: {urls:?}"
    );
}
