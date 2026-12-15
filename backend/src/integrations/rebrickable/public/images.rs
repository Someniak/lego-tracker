//! Rebrickable's public set/part CDN URLs and image-key rules.
use super::colours::colour_id;

/// Rebrickable's "[No Color/Any Color]" id: the part's shape rendered without a
/// colour claim. Used when the collector's colour is not one we can resolve.
pub const NO_COLOUR_ID: &str = "9999";

pub fn set_image_url(normalized_set_number: &str) -> String {
    format!("https://cdn.rebrickable.com/media/sets/{normalized_set_number}.jpg")
}

/// Part numbers in image URLs are lowercased: the LDraw CDN is case-sensitive
/// and `3062B` is a 404 where `3062b` is not. It also rejects anything outside
/// LDraw-safe characters, which doubles as a path-traversal guard.
pub fn normalize_image_part_number(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return None;
    }
    let ok = trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    ok.then(|| trimmed.to_ascii_lowercase())
}

/// Canonical cache key for a raw `number:colour` part image request. Unknown
/// colours collapse to the neutral id so different spellings share one row.
pub fn canonical_part_image_key(raw: &str) -> Option<String> {
    let (number, colour) = raw.split_once(':').unwrap_or((raw, ""));
    let number = normalize_image_part_number(number)?;
    let colour = colour.trim().to_ascii_lowercase().replace("grey", "gray");
    let colour = if colour_id(&colour).is_some() {
        colour
    } else {
        NO_COLOUR_ID.to_string()
    };
    Some(format!("{number}:{colour}"))
}

/// Candidate part renders, known colour first then the neutral fallback. The
/// colour is a canonical name (or the neutral id); only the LDraw namespace is
/// asked.
pub fn part_image_urls(number: &str, colour: &str) -> Vec<String> {
    let mut urls = Vec::with_capacity(2);
    if colour != NO_COLOUR_ID {
        if let Some(id) = colour_id(colour) {
            urls.push(format!(
                "https://cdn.rebrickable.com/media/parts/ldraw/{id}/{number}.png"
            ));
        }
    }
    urls.push(format!(
        "https://cdn.rebrickable.com/media/parts/ldraw/{NO_COLOUR_ID}/{number}.png"
    ));
    urls
}
