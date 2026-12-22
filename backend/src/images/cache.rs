//! Image cache persistence and fetch-once flow.
use std::io::Read;

use sqlx::SqlitePool;

use crate::error::{ApiResult, ServiceError};
use crate::integrations::http::{redact_url, transport_kind};
use crate::repositories::images as repo;

use super::{Kind, Sources, image_key_for, normalize_image_key};

/// Maximum stored image size. The reader is wrapped in `Read::take` at this
/// limit + 1, so a gzip-compressed response that expands past the cap is
/// rejected before it can grow memory or be written to SQLite.
pub const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;

/// A stored image, ready to serve.
pub struct StoredImage {
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// Normalise a media type and accept only raster image types.
///
/// The images are served from our own origin, so allowing SVG (or any other
/// active content) would let cached bytes run script in the app's origin.
/// Parameters are dropped and `image/jpg` is folded into `image/jpeg`; every
/// unrecognised type — including `image/svg+xml` — is rejected.
fn raster_content_type(raw: &str) -> Option<String> {
    let media_type = raw.split(';').next()?.trim().to_ascii_lowercase();
    let canonical = match media_type.as_str() {
        "image/png" => "image/png",
        "image/jpeg" | "image/jpg" => "image/jpeg",
        "image/gif" => "image/gif",
        "image/webp" => "image/webp",
        "image/bmp" => "image/bmp",
        "image/avif" => "image/avif",
        "image/tiff" => "image/tiff",
        "image/x-icon" | "image/vnd.microsoft.icon" => "image/x-icon",
        _ => return None,
    };
    Some(canonical.to_string())
}

/// Read a stored image. `Ok(None)` means we have never looked.
pub async fn read(
    pool: &SqlitePool,
    kind: Kind,
    key: &str,
) -> ApiResult<Option<Option<StoredImage>>> {
    let Some(canonical) = normalize_image_key(kind, key) else {
        return Ok(None);
    };
    read_canonical(pool, kind, &canonical).await
}

async fn read_canonical(
    pool: &SqlitePool,
    kind: Kind,
    canonical: &str,
) -> ApiResult<Option<Option<StoredImage>>> {
    let id = image_key_for(kind, canonical);
    let row = repo::read_image(pool, &id).await?;

    Ok(row.map(|(content_type, bytes, missing)| {
        if missing == 1 {
            // Known to have no image. Distinct from "unknown".
            return None;
        }
        // Legacy rows may carry a non-raster type such as image/svg+xml from
        // before the fetch allowlist existed. Never serve those from our
        // origin; treat them as a known miss so they are not refetched on
        // every request either.
        match raster_content_type(&content_type) {
            Some(content_type) => Some(StoredImage {
                content_type,
                bytes,
            }),
            None => {
                tracing::warn!(%content_type, "ignoring non-raster image cache row");
                None
            }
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
    let Some(canonical) = sources.canonical_key(kind, key) else {
        return Ok(None);
    };
    fetch_and_store_canonical(pool, sources, kind, &canonical).await
}

async fn fetch_and_store_canonical(
    pool: &SqlitePool,
    sources: &Sources,
    kind: Kind,
    canonical: &str,
) -> ApiResult<Option<StoredImage>> {
    let urls = sources.urls_for(kind, canonical);
    let id = image_key_for(kind, canonical);

    let (found, transient) = tokio::task::spawn_blocking(move || {
        let mut transient: Option<ServiceError> = None;
        for url in urls {
            let safe_url = redact_url(&url);
            match ureq::get(&url)
                .set("User-Agent", crate::integrations::http::BROWSER_UA)
                .timeout(std::time::Duration::from_secs(20))
                .call()
            {
                Ok(res) => {
                    let Some(content_type) =
                        raster_content_type(res.header("Content-Type").unwrap_or("image/png"))
                    else {
                        // Guard against HTML error pages or SVG served with
                        // 200: only raster image types are ever cached.
                        tracing::debug!(%safe_url, "skipping non-raster image response");
                        continue;
                    };
                    if let Some(declared) = res
                        .header("Content-Length")
                        .and_then(|value| value.trim().parse::<u64>().ok())
                        && declared > MAX_IMAGE_BYTES as u64
                    {
                        tracing::warn!(
                            %safe_url,
                            size = declared,
                            limit = MAX_IMAGE_BYTES,
                            "image response too large"
                        );
                        transient.get_or_insert_with(|| {
                            ServiceError::domain(
                                "image_unavailable",
                                "The image is too large to store.",
                                axum::http::StatusCode::BAD_GATEWAY,
                            )
                        });
                        continue;
                    }
                    // `into_reader` is a `dyn Read` (and decompresses gzip
                    // transparently), so `Read::take` bounds both the wire
                    // bytes and the expanded body before anything is stored.
                    let mut bytes = Vec::new();
                    let mut reader = Read::take(res.into_reader(), MAX_IMAGE_BYTES as u64 + 1);
                    match Read::read_to_end(&mut reader, &mut bytes) {
                        Ok(_) if bytes.len() > MAX_IMAGE_BYTES => {
                            tracing::warn!(
                                %safe_url,
                                size = bytes.len(),
                                limit = MAX_IMAGE_BYTES,
                                "image response too large"
                            );
                            transient.get_or_insert_with(|| {
                                ServiceError::domain(
                                    "image_unavailable",
                                    "The image is too large to store.",
                                    axum::http::StatusCode::BAD_GATEWAY,
                                )
                            });
                            continue;
                        }
                        Ok(_) if !bytes.is_empty() => {
                            return (Some((url, content_type, bytes)), None);
                        }
                        Ok(_) => continue,
                        Err(err) => {
                            tracing::warn!(%safe_url, error = %err, "image read failed");
                            transient.get_or_insert_with(|| {
                                ServiceError::domain(
                                    "image_unavailable",
                                    "The image could not be read right now.",
                                    axum::http::StatusCode::BAD_GATEWAY,
                                )
                            });
                            continue;
                        }
                    }
                }
                // 404 is the common case: that source has no picture for this
                // set. Move on to the next CDN.
                Err(ureq::Error::Status(404, _)) => continue,
                Err(ureq::Error::Status(429, _)) => {
                    tracing::warn!(%safe_url, "image CDN rate-limited the request");
                    transient.get_or_insert_with(|| {
                        ServiceError::domain(
                            "image_rate_limited",
                            "An image source is rate-limiting requests. Try again shortly.",
                            axum::http::StatusCode::TOO_MANY_REQUESTS,
                        )
                    });
                    continue;
                }
                Err(err) => {
                    tracing::warn!(
                        %safe_url,
                        error = %transport_kind(&err),
                        "image fetch failed"
                    );
                    transient.get_or_insert_with(|| {
                        ServiceError::domain(
                            "image_unreachable",
                            "The image could not be fetched right now.",
                            axum::http::StatusCode::BAD_GATEWAY,
                        )
                    });
                    continue;
                }
            }
        }
        (None, transient)
    })
    .await
    .map_err(|err| {
        tracing::error!(error = %err, "image task panicked");
        ServiceError::Internal("The image lookup failed.".into())
    })?;

    if found.is_none()
        && let Some(err) = transient
    {
        // A failed CDN is not "this set has no picture". Returning the error
        // leaves the key unknown so the next request can try again instead
        // of permanently recording a rate-limited image as missing.
        return Err(err);
    }

    match found {
        Some((url, content_type, bytes)) => {
            let size = bytes.len() as i64;
            repo::save_image(
                pool,
                &id,
                kind.as_str(),
                &url,
                &content_type,
                &bytes,
                &chrono::Utc::now().to_rfc3339(),
            )
            .await?;

            tracing::info!(key = %id, url = %redact_url(&url), size, "cached image");
            Ok(Some(StoredImage {
                content_type,
                bytes,
            }))
        }
        None => {
            // Remember the miss so we do not hammer three CDNs on every request.
            repo::save_missing_image(pool, &id, kind.as_str(), &chrono::Utc::now().to_rfc3339())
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
    let Some(canonical) = sources.canonical_key(kind, key) else {
        return Ok(None);
    };
    if let Some(cached) = read_canonical(pool, kind, &canonical).await? {
        return Ok(cached);
    }
    fetch_and_store_canonical(pool, sources, kind, &canonical).await
}

/// How many images are cached, and how many bytes they take. For `/api/catalog/status`,
/// so the collector can see the cache growing.
pub async fn stats(pool: &SqlitePool) -> ApiResult<(i64, i64)> {
    repo::stats(pool).await
}
