//! Image cache persistence and fetch-once flow.
use sqlx::SqlitePool;

use crate::error::{ApiResult, ServiceError};
use crate::repositories::images as repo;

use super::{Kind, Sources, image_key, normalize_image_key};

/// A stored image, ready to serve.
pub struct StoredImage {
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// Read a stored image. `Ok(None)` means we have never looked.
pub async fn read(
    pool: &SqlitePool,
    kind: Kind,
    key: &str,
) -> ApiResult<Option<Option<StoredImage>>> {
    if normalize_image_key(kind, key).is_none() {
        return Ok(None);
    }
    let id = image_key(kind, key);
    let row = repo::read_image(pool, &id).await?;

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
    if normalize_image_key(kind, key).is_none() {
        return Ok(None);
    }
    let urls = sources.urls(kind, key);
    let id = image_key(kind, key);

    let (found, transient) = tokio::task::spawn_blocking(move || {
        let mut transient: Option<ServiceError> = None;
        for url in urls {
            match ureq::get(&url)
                .set("User-Agent", crate::integrations::brickset_page::BROWSER_UA)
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
                        Ok(_) if !bytes.is_empty() => {
                            return (Some((url, content_type, bytes)), None);
                        }
                        Ok(_) => continue,
                        Err(err) => {
                            tracing::warn!(%url, error = %err, "image read failed");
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
                // part. Move on to the next CDN.
                Err(ureq::Error::Status(404, _)) => continue,
                Err(ureq::Error::Status(429, _)) => {
                    tracing::warn!(%url, "image CDN rate-limited the request");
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
                    tracing::warn!(%url, error = %err, "image fetch failed");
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

    if found.is_none() {
        if let Some(err) = transient {
            // A failed CDN is not "this set has no picture". Returning the error
            // leaves the key unknown so the next request can try again instead
            // of permanently recording a rate-limited image as missing.
            return Err(err);
        }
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

            tracing::info!(key = %id, %url, size, "cached image");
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
    if let Some(cached) = read(pool, kind, key).await? {
        return Ok(cached);
    }
    fetch_and_store(pool, sources, kind, key).await
}

/// How many images are cached, and how many bytes they take. For `/api/catalog/status`,
/// so the collector can see the cache growing.
pub async fn stats(pool: &SqlitePool) -> ApiResult<(i64, i64)> {
    repo::stats(pool).await
}
