//! Permanent image cache.
//!
//! Pictures are the one thing every catalog source gives away for free: all
//! three CDNs serve a set image from the set number alone, with no key and no
//! account. So we fetch each image exactly once and keep the **bytes** in
//! SQLite forever, rather than hotlinking a URL:
//!
//! * a CDN can withdraw or rename an image, and a collection maintained for
//!   years should not lose its pictures when that happens;
//! * the SPA then serves them from our own origin — no third-party request from
//!   the browser, and it works with no network;
//! * one request per image, ever, which is the polite way to use a free CDN.
//!
//! A **negative** result is cached too. Most obscure parts have no picture, and
//! re-asking on every page load would be slow and rude. `missing = 1` records
//! "we looked and there is nothing", which is different from "not looked yet".
use sqlx::SqlitePool;

use crate::error::{ApiResult, ServiceError};

/// A stored image, ready to serve.
pub struct StoredImage {
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// What an image key refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Set,
    Part,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Set => "set",
            Kind::Part => "part",
        }
    }
}

/// Where images are read from.
///
/// A struct rather than a global, for the same reason as `catalog::Source`:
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
    fn urls(&self, kind: Kind, key: &str) -> Vec<String> {
        let urls = match kind {
            // key is "10305-1"; BrickLink wants the number without the variant.
            Kind::Set => {
                let number = key.split('-').next().unwrap_or(key);
                vec![
                    format!("https://images.brickset.com/sets/images/{key}.jpg"),
                    format!("https://cdn.rebrickable.com/media/sets/{key}.jpg"),
                    format!("https://img.bricklink.com/ItemImage/SN/0/{number}-1.png"),
                ]
            }
            // key is "3001:Red" (part number : colour *name*).
            //
            // Only the LDraw CDN is asked, and only in the Rebrickable colour
            // namespace — see `colour_id` for why mixing it with BrickLink's
            // was a bug.
            Kind::Part => {
                let mut parts = key.splitn(2, ':');
                let number = match normalize_part_number(parts.next().unwrap_or(key)) {
                    Some(n) => n,
                    None => return Vec::new(),
                };
                let colour = parts.next().unwrap_or("");

                let mut urls = Vec::with_capacity(2);
                if let Some(id) = colour_id(colour) {
                    urls.push(format!(
                        "https://cdn.rebrickable.com/media/parts/ldraw/{id}/{number}.png"
                    ));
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

/// Resolve a colour **name** to a Rebrickable/LDraw colour id.
///
/// This exists because there are two colour-id namespaces and mixing them is a
/// silent, permanent data bug. BrickLink's `ItemImage/PN/<id>/` counts
/// `4 = Orange` and `11 = Black`; Rebrickable's LDraw CDN counts `4 = Red` and
/// `11 = Light Turquoise`. Asking BrickLink with a Rebrickable id therefore
/// returns a real image of the wrong colour — and since image bytes are cached
/// forever, that wrong image would be wrong for good.
///
/// So a colour *name* is the input, and only the LDraw namespace is used.
/// `None` means "we do not know this colour", which falls back to the neutral
/// render rather than to a guess.
///
/// The table covers the colours that actually appear in bulk; a rare one is
/// better served by a colourless render than by an invented id.
fn colour_id(name: &str) -> Option<&'static str> {
    // "grey" is the same colour as "gray", and collectors spell it both ways.
    let normalised = name.trim().to_ascii_lowercase().replace("grey", "gray");
    if normalised.is_empty() {
        return None;
    }
    COLOURS
        .iter()
        .find(|(colour, _)| *colour == normalised)
        .map(|(_, id)| *id)
}

/// `(lowercase name, Rebrickable colour id)`, most common first.
const COLOURS: &[(&str, &str)] = &[
    ("black", "0"),
    ("blue", "1"),
    ("green", "2"),
    ("dark turquoise", "3"),
    ("red", "4"),
    ("dark pink", "5"),
    ("brown", "6"),
    ("light gray", "7"),
    ("dark gray", "8"),
    ("bright green", "10"),
    ("yellow", "14"),
    ("white", "15"),
    ("tan", "19"),
    ("orange", "25"),
    ("magenta", "26"),
    ("lime", "27"),
    ("dark tan", "28"),
    ("bright pink", "29"),
    ("medium lavender", "30"),
    ("lavender", "31"),
    ("trans-dark blue", "33"),
    ("trans-green", "34"),
    ("trans-red", "36"),
    ("trans-light blue", "41"),
    ("trans-yellow", "46"),
    ("trans-clear", "47"),
    ("reddish brown", "70"),
    ("light bluish gray", "71"),
    ("dark bluish gray", "72"),
    ("medium blue", "73"),
    ("light nougat", "78"),
    ("metallic silver", "80"),
    ("metallic gold", "82"),
    ("medium nougat", "84"),
    ("dark purple", "85"),
    ("nougat", "92"),
    ("pearl light gray", "135"),
    ("yellowish green", "158"),
    ("flat silver", "179"),
    ("trans-orange", "182"),
    ("bright light orange", "191"),
    ("bright light blue", "212"),
    ("bright light yellow", "226"),
    ("dark blue", "272"),
    ("dark green", "288"),
    ("pearl gold", "297"),
    ("dark brown", "308"),
    ("dark red", "320"),
    ("dark azure", "321"),
    ("medium azure", "322"),
    ("light aqua", "323"),
    ("olive green", "326"),
    ("sand green", "378"),
    ("sand blue", "379"),
    ("dark orange", "484"),
    ("coral", "1050"),
];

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

/// Build the cache key for an image.
///
/// The part key includes the colour *name*, not an id, so the key means the same
/// thing regardless of which CDN answered — and so a part image cannot be
/// confused with one fetched under a different colour namespace.
pub fn image_key(kind: Kind, key: &str) -> String {
    match kind {
        Kind::Set => format!("{}:{key}", kind.as_str()),
        Kind::Part => {
            let mut parts = key.splitn(2, ':');
            let number = normalize_part_number(parts.next().unwrap_or(key)).unwrap_or_default();
            let colour = parts.next().unwrap_or("").trim().to_ascii_lowercase();
            format!("{}:{number}:{colour}", kind.as_str())
        }
    }
}

/// Read a stored image. `Ok(None)` means we have never looked.
pub async fn read(
    pool: &SqlitePool,
    kind: Kind,
    key: &str,
) -> ApiResult<Option<Option<StoredImage>>> {
    let id = image_key(kind, key);
    let row: Option<(String, Vec<u8>, i64)> =
        sqlx::query_as("SELECT content_type, bytes, missing FROM images WHERE image_key = ?")
            .bind(&id)
            .fetch_optional(pool)
            .await?;

    Ok(row.map(|(content_type, bytes, missing)| {
        if missing == 1 {
            // Known to have no image. Distinct from "unknown".
            None
        } else {
            Some(StoredImage {
                content_type,
                bytes,
            })
        }
    }))
}

/// Fetch an image from the first CDN that has it, and store it permanently.
///
/// Returns `Ok(None)` when no source had the image — that negative is cached so
/// we do not ask again.
pub async fn fetch_and_store(
    pool: &SqlitePool,
    sources: &Sources,
    kind: Kind,
    key: &str,
) -> ApiResult<Option<StoredImage>> {
    let urls = sources.urls(kind, key);
    let id = image_key(kind, key);

    let found = tokio::task::spawn_blocking(move || {
        for url in urls {
            match ureq::get(&url)
                .set(
                    "User-Agent",
                    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 \
                     (KHTML, like Gecko) Chrome/120.0 Safari/537.36",
                )
                .timeout(std::time::Duration::from_secs(20))
                .call()
            {
                Ok(res) => {
                    let content_type = res
                        .header("Content-Type")
                        .unwrap_or("image/png")
                        .to_string();
                    // Guard against an HTML error page served with 200.
                    if !content_type.starts_with("image/") {
                        continue;
                    }
                    // `into_reader` is a `dyn Read`, so use `Read::read_to_end`
                    // rather than the `bytes()` extension method.
                    let mut bytes = Vec::new();
                    match std::io::Read::read_to_end(&mut res.into_reader(), &mut bytes) {
                        Ok(_) if !bytes.is_empty() => return Some((url, content_type, bytes)),
                        Ok(_) => continue,
                        Err(err) => {
                            tracing::warn!(%url, error = %err, "image read failed");
                            continue;
                        }
                    }
                }
                // 404 is the common case: that source has no picture for this
                // part. Move on to the next CDN.
                Err(ureq::Error::Status(404, _)) => continue,
                Err(err) => {
                    tracing::warn!(%url, error = %err, "image fetch failed");
                    continue;
                }
            }
        }
        None
    })
    .await
    .map_err(|err| {
        tracing::error!(error = %err, "image task panicked");
        ServiceError::Internal("The image lookup failed.".into())
    })?;

    match found {
        Some((url, content_type, bytes)) => {
            let size = bytes.len() as i64;
            sqlx::query(
                "INSERT INTO images (image_key, kind, source_url, content_type, bytes, byte_size, fetched_at, missing)
                 VALUES (?, ?, ?, ?, ?, ?, ?, 0)
                 ON CONFLICT (image_key) DO UPDATE SET
                     source_url = excluded.source_url,
                     content_type = excluded.content_type,
                     bytes = excluded.bytes,
                     byte_size = excluded.byte_size,
                     fetched_at = excluded.fetched_at,
                     missing = 0",
            )
            .bind(&id)
            .bind(kind.as_str())
            .bind(&url)
            .bind(&content_type)
            .bind(&bytes)
            .bind(size)
            .bind(chrono::Utc::now().to_rfc3339())
            .execute(pool)
            .await?;

            tracing::info!(key = %id, %url, size, "cached image");
            Ok(Some(StoredImage {
                content_type,
                bytes,
            }))
        }
        None => {
            // Remember the miss so we do not hammer three CDNs on every request.
            sqlx::query(
                "INSERT INTO images (image_key, kind, source_url, content_type, bytes, byte_size, fetched_at, missing)
                 VALUES (?, ?, '', '', X'', 0, ?, 1)
                 ON CONFLICT (image_key) DO NOTHING",
            )
            .bind(&id)
            .bind(kind.as_str())
            .bind(chrono::Utc::now().to_rfc3339())
            .execute(pool)
            .await?;
            tracing::debug!(key = %id, "no image found; recorded the miss");
            Ok(None)
        }
    }
}

/// Read through the cache: return the stored image, or fetch it once.
pub async fn get(
    pool: &SqlitePool,
    sources: &Sources,
    kind: Kind,
    key: &str,
) -> ApiResult<Option<StoredImage>> {
    if let Some(cached) = read(pool, kind, key).await? {
        return Ok(cached);
    }
    fetch_and_store(pool, sources, kind, key).await
}

/// How many images are cached, and how many bytes they take. For `/api/catalog/status`,
/// so the collector can see the cache growing.
pub async fn stats(pool: &SqlitePool) -> ApiResult<(i64, i64)> {
    let row: (i64, i64) = sqlx::query_as(
        "SELECT COUNT(*), COALESCE(SUM(byte_size), 0) FROM images WHERE missing = 0",
    )
    .fetch_one(pool)
    .await?;
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_name_resolves_in_the_ldraw_namespace_only() {
        // The bug this pins: Rebrickable's 4 is Red, BrickLink's 4 is Orange.
        assert_eq!(colour_id("Red"), Some("4"));
        assert_eq!(colour_id("red"), Some("4"));
        assert_eq!(colour_id("  Red  "), Some("4"));
        assert_eq!(colour_id("Light Bluish Gray"), Some("71"));
        assert_eq!(colour_id("Black"), Some("0"));
        assert_eq!(colour_id("White"), Some("15"));
    }

    #[test]
    fn grey_and_gray_are_the_same_colour() {
        // Collectors spell it both ways, and a silent miss is worse than a hit.
        assert_eq!(
            colour_id("Light Bluish Grey"),
            colour_id("Light Bluish Gray")
        );
        assert_eq!(colour_id("light bluish grey"), Some("71"));
    }

    #[test]
    fn an_unknown_colour_resolves_to_nothing_rather_than_a_guess() {
        assert_eq!(colour_id(""), None);
        assert_eq!(colour_id("   "), None);
        assert_eq!(colour_id("Not A Real Colour"), None);
    }

    #[test]
    fn a_part_number_is_validated_before_it_reaches_a_url() {
        assert_eq!(normalize_part_number("3001").as_deref(), Some("3001"));
        // LDraw ids are lowercase; the CDN 404s the uppercase form.
        assert_eq!(normalize_part_number("3062B").as_deref(), Some("3062b"));
        assert!(normalize_part_number("").is_none());
        assert!(normalize_part_number("../../etc/passwd").is_none());
        assert!(normalize_part_number("3001/x").is_none());
        assert!(normalize_part_number("3001?x=1").is_none());
        assert!(normalize_part_number(&"9".repeat(40)).is_none());
    }

    #[test]
    fn part_urls_use_the_colour_name_and_never_bricklink_ids() {
        let urls = Sources::live().urls(Kind::Part, "3001:Red");
        assert_eq!(
            urls,
            vec![
                "https://cdn.rebrickable.com/media/parts/ldraw/4/3001.png",
                "https://cdn.rebrickable.com/media/parts/ldraw/9999/3001.png",
            ]
        );
        // No BrickLink URL: its colour ids are a different namespace, and a
        // wrong image would be cached permanently.
        assert!(urls.iter().all(|u| !u.contains("bricklink")));
    }

    #[test]
    fn an_unresolvable_colour_still_gets_the_neutral_render() {
        let urls = Sources::live().urls(Kind::Part, "3001:Sparkle");
        assert_eq!(
            urls,
            vec!["https://cdn.rebrickable.com/media/parts/ldraw/9999/3001.png"]
        );
    }

    #[test]
    fn a_part_key_is_normalised_so_one_colour_is_one_cache_row() {
        // Same part, same colour, three spellings: one row, not three.
        let a = image_key(Kind::Part, "3062B:Red");
        let b = image_key(Kind::Part, " 3062b :RED ");
        assert_eq!(a, b);
        assert_eq!(a, "part:3062b:red");
        // A different colour is a different image, so a different row.
        assert_ne!(a, image_key(Kind::Part, "3062b:blue"));
        // And a set key is untouched by the part normalisation.
        assert_eq!(image_key(Kind::Set, "10305-1"), "set:10305-1");
    }
}
