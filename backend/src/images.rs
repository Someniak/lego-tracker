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
            // key is "3001:4" (part number : BrickLink colour id).
            Kind::Part => {
                let mut parts = key.splitn(2, ':');
                let number = parts.next().unwrap_or(key);
                let colour = parts.next().unwrap_or("0");
                vec![
                    format!("https://img.bricklink.com/ItemImage/PN/{colour}/{number}.png"),
                    // LDraw renders exist for almost every part; the fallback
                    // when a colour has no rendered photo.
                    format!("https://cdn.rebrickable.com/media/parts/ldraw/{colour}/{number}.png"),
                    format!("https://cdn.rebrickable.com/media/parts/ldraw/0/{number}.png"),
                ]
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

/// Build the cache key for an image.
pub fn image_key(kind: Kind, key: &str) -> String {
    format!("{}:{key}", kind.as_str())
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
