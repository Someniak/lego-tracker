//! Image source URLs and key normalisation.
use super::colours::colour_id;
use crate::integrations::brickset_page::normalize_set_number;

/// What an image key refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Set,
    Part,
}

impl Kind {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Kind::Set => "set",
            Kind::Part => "part",
        }
    }
}

/// Where images are read from.
///
/// A struct rather than a global, for the same reason as `brickset_page::Source`:
/// `cargo test` runs tests in parallel threads in one process, so a shared
/// environment variable lets one test's fake server leak into another's client.
#[derive(Clone)]
pub struct Sources {
    /// Hosts to try, in order. Empty means the real CDNs.
    hosts: Vec<String>,
}

impl Sources {
    /// The real CDNs.
    pub fn live() -> Self {
        Self { hosts: Vec::new() }
    }

    /// A single host, for tests. Every candidate URL keeps its path and gets
    /// this host instead.
    pub fn fixed(base_url: impl Into<String>) -> Self {
        Self {
            hosts: vec![base_url.into().trim_end_matches('/').to_string()],
        }
    }

    /// `IMAGE_BASE_URL` when set (local development against saved files),
    /// otherwise the live CDNs.
    pub fn from_env() -> Self {
        match std::env::var(BASE_URL_ENV) {
            Ok(v) if !v.trim().is_empty() => Self::fixed(v),
            _ => Self::live(),
        }
    }

    /// Candidate URLs for a key, in order, rewritten onto the override host if
    /// one is configured.
    pub fn urls(&self, kind: Kind, key: &str) -> Vec<String> {
        let Some(normalized) = normalize_image_key(kind, key) else {
            return Vec::new();
        };
        let urls = match kind {
            // key is "10305-1"; BrickLink wants the number without the variant.
            Kind::Set => {
                let number = normalized.split('-').next().unwrap_or(&normalized);
                vec![
                    format!("https://images.brickset.com/sets/images/{normalized}.jpg"),
                    format!("https://cdn.rebrickable.com/media/sets/{normalized}.jpg"),
                    format!("https://img.bricklink.com/ItemImage/SN/0/{number}-1.png"),
                ]
            }
            // key is "3001:Red" (part number : colour *name*).
            //
            // Only the LDraw CDN is asked, and only in the Rebrickable colour
            // namespace — see `colour_id` for why mixing it with BrickLink's
            // was a bug.
            Kind::Part => {
                let (number, colour) = normalized.split_once(':').unwrap_or((&normalized, ""));
                let mut urls = Vec::with_capacity(2);
                if colour != NO_COLOUR_ID {
                    if let Some(id) = colour_id(colour) {
                        urls.push(format!(
                            "https://cdn.rebrickable.com/media/parts/ldraw/{id}/{number}.png"
                        ));
                    }
                }
                // Neutral render, for a colour we have no id for. It is the
                // shape without a colour claim, which is honest.
                urls.push(format!(
                    "https://cdn.rebrickable.com/media/parts/ldraw/{NO_COLOUR_ID}/{number}.png"
                ));
                urls
            }
        };

        if self.hosts.is_empty() {
            return urls;
        }
        let host = &self.hosts[0];
        urls.into_iter()
            .map(|url| {
                let path = url
                    .split_once("://")
                    .map(|(_, rest)| rest)
                    .and_then(|rest| rest.split_once('/'))
                    .map(|(_, path)| path)
                    .unwrap_or("");
                format!("{host}/{path}")
            })
            .collect()
    }
}

/// Overrides every CDN host when set, so local development can point at saved
/// files instead of the network.
const BASE_URL_ENV: &str = "IMAGE_BASE_URL";

/// Rebrickable's "[No Color/Any Color]" id: the part's shape rendered without a
/// colour claim. Used when the collector's colour is not one we can resolve.
const NO_COLOUR_ID: &str = "9999";

/// Validate a part number before it reaches a URL path.
///
/// The part number is user input and is interpolated into a CDN path, so it is
/// restricted to the characters LDraw ids actually use. LDraw writes variants
/// with a lowercase suffix (`3062b`), and the CDN is case-sensitive — `3062B`
/// is a 404 — so the number is lowercased here rather than at every caller.
pub fn normalize_part_number(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 32 {
        return None;
    }
    let ok = trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !ok {
        return None;
    }
    Some(trimmed.to_ascii_lowercase())
}

/// Validate and canonicalise a raw image route key.
///
/// Set keys are normalised set numbers. Part keys are
/// `normalised-number:canonical-colour`; unknown colours all collapse to the
/// neutral id so every spelling of "an unknown colour" shares one cache row.
pub fn normalize_image_key(kind: Kind, key: &str) -> Option<String> {
    match kind {
        Kind::Set => normalize_set_number(key),
        Kind::Part => {
            let mut parts = key.splitn(2, ':');
            let number = normalize_part_number(parts.next().unwrap_or(key))?;
            let colour = parts.next().unwrap_or("").trim().to_ascii_lowercase();
            let colour = colour.replace("grey", "gray");
            let colour = if colour_id(&colour).is_some() {
                colour
            } else {
                NO_COLOUR_ID.to_string()
            };
            Some(format!("{number}:{colour}"))
        }
    }
}

/// Build the cache key for an image.
///
/// The part key includes the colour *name*, not an id, so the key means the same
/// thing regardless of which CDN answered — and so a part image cannot be
/// confused with one fetched under a different colour namespace. Unknown
/// colours use the neutral id so they share a single cached row.
pub fn image_key(kind: Kind, key: &str) -> String {
    let normalized = normalize_image_key(kind, key)
        .unwrap_or_else(|| key.trim().to_ascii_lowercase().replace("grey", "gray"));
    format!("{}:{normalized}", kind.as_str())
}
