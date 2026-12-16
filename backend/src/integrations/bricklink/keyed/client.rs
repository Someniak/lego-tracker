//! BrickLink Store API client and cache.
use std::collections::BTreeMap;

use serde::de::DeserializeOwned;

use crate::error::{ApiResult, ServiceError};
use crate::repositories::provider_cache;

use super::parse::{
    SetItem, SetSubset, build_set_info, http_status_for, parse_envelope, upstream_error,
    validate_set_number,
};

/// BrickLink's base URL for the Store API, version 1.
const BASE_URL: &str = "https://api.bricklink.com/api/store/v1";

/// Overrides `BASE_URL` when set. Used for local development against a recorded
/// fixture, and by the end-to-end test that aims the client at a fake server:
/// the signature base string includes the URL, so this changes the signature too
/// — which is exactly what that fake server asserts.
const BASE_URL_ENV: &str = "BRICKLINK_BASE_URL";

/// How long a cached catalog lookup stays usable. Sets do not change; this is
/// long on purpose and only exists so a corrected entry eventually refreshes.
pub const CACHE_TTL_DAYS: i64 = 30;

/// Namespace inside the shared provider cache table.
const CACHE_NAMESPACE: &str = "bricklink";

#[derive(Clone)]
pub struct BrickLink {
    pub(super) consumer_key: String,
    pub(super) consumer_secret: String,
    pub(super) token_value: String,
    pub(super) token_secret: String,
    /// Where requests go. A field rather than a global read at request time: two
    /// clients aimed at different hosts must be able to coexist in one process,
    /// which is exactly what the parallel test run does.
    pub(super) base_url: String,
}

impl std::fmt::Debug for BrickLink {
    /// Never let a secret reach a log line through `{:?}`, which is exactly how
    /// these things leak (`tracing::debug!(?client)` in a future edit).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrickLink")
            .field("consumer_key", &"<redacted>")
            .field("configured", &self.is_configured())
            .finish()
    }
}

/// One row of a set's contents, from `/items/SET/{no}/subsets`.
///
/// A subset is either a **part** (item type `PART`) or a **minifig**
/// (`MINIFIG`), which is why the piece total has to filter on the type rather
/// than trust the row count.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SubsetRow {
    pub item_type: String,
    pub item_no: String,
    pub item_name: String,
    pub color_name: String,
    pub quantity: i64,
    pub is_counterpart: bool,
}

/// A set as BrickLink describes it.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SetInfo {
    pub set_number: String,
    pub name: String,
    pub category_id: i64,
    pub category_name: String,
    pub year_released: Option<i64>,
    /// Sum of PART rows in the subset listing — what a collector means by
    /// "how many pieces is this set".
    pub piece_count: i64,
    /// Count of MINIFIG rows.
    pub minifig_count: i64,
    /// Number of distinct catalog lines (parts + minifigs), for the breakdown.
    pub distinct_parts: i64,
    /// The raw subset rows, so the UI can show the parts breakdown.
    pub subsets: Vec<SubsetRow>,
    /// True when the whole answer came from the SQLite cache, so the UI can say
    /// so instead of implying a live lookup. Set by `fetch_set`.
    pub from_cache: bool,
}

impl BrickLink {
    /// Read credentials from the environment. A missing or partial set yields an
    /// unconfigured client rather than a startup failure: the app is fully usable
    /// without BrickLink, and failing to boot because an optional integration is
    /// unset would be the wrong trade.
    pub fn from_env() -> Self {
        let read = |key: &str| std::env::var(key).unwrap_or_default().trim().to_string();
        let base_url = std::env::var(BASE_URL_ENV)
            .map(|v| v.trim_end_matches('/').to_string())
            .unwrap_or_else(|_| BASE_URL.to_string());
        Self::new(
            &read("BRICKLINK_CONSUMER_KEY"),
            &read("BRICKLINK_CONSUMER_SECRET"),
            &read("BRICKLINK_TOKEN_VALUE"),
            &read("BRICKLINK_TOKEN_SECRET"),
            base_url,
        )
    }

    /// Build a client against an explicit host. `from_env` is the normal path;
    /// this exists so a test can point at its own server without touching the
    /// process environment (which is shared, and would race under `cargo test`).
    pub fn new(
        consumer_key: &str,
        consumer_secret: &str,
        token_value: &str,
        token_secret: &str,
        base_url: impl Into<String>,
    ) -> Self {
        Self {
            consumer_key: consumer_key.to_string(),
            consumer_secret: consumer_secret.to_string(),
            token_value: token_value.to_string(),
            token_secret: token_secret.to_string(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
        }
    }

    /// True only when all four credentials are present.
    pub fn is_configured(&self) -> bool {
        !self.consumer_key.is_empty()
            && !self.consumer_secret.is_empty()
            && !self.token_value.is_empty()
            && !self.token_secret.is_empty()
    }

    /// Look up a set plus its contents. `force` skips the cache (the "refresh"
    /// button), which costs one request per resource.
    pub async fn fetch_set(
        &self,
        pool: &sqlx::SqlitePool,
        set_number: &str,
        force: bool,
    ) -> ApiResult<SetInfo> {
        // Order matters: reject a malformed set number before reporting a missing
        // integration, or an unconfigured instance answers "BrickLink is not set
        // up" to input that could never be valid anyway. Input errors first.
        let number = set_number.trim();
        validate_set_number(number)?;

        if !self.is_configured() {
            return Err(ServiceError::domain(
                "bricklink_not_configured",
                "BrickLink is not configured on this instance.",
                axum::http::StatusCode::SERVICE_UNAVAILABLE,
            ));
        }

        // Two upstream resources: the item itself, and its subset listing.
        let (item, item_cached): (SetItem, bool) = self
            .get_cached(
                pool,
                &format!("set:{number}"),
                &format!("items/SET/{number}"),
                force,
            )
            .await?;
        let (subsets, subsets_cached): (Vec<SetSubset>, bool) = self
            .get_cached(
                pool,
                &format!("subsets:{number}"),
                &format!("items/SET/{number}/subsets"),
                force,
            )
            .await?;

        let mut info = build_set_info(number, item, subsets);
        // Only claim "from cache" when no request was needed at all: a half-cached
        // answer did cost a request, and saying otherwise makes the rate-limit
        // budget impossible to reason about.
        info.from_cache = item_cached && subsets_cached;
        Ok(info)
    }

    /// Cached GET. Returns the `data` member, deserialised, plus whether it came
    /// from the cache rather than the wire.
    async fn get_cached<T: DeserializeOwned>(
        &self,
        pool: &sqlx::SqlitePool,
        cache_key: &str,
        path: &str,
        force: bool,
    ) -> ApiResult<(T, bool)> {
        if !force {
            if let Some(payload) = read_cache(pool, cache_key).await? {
                match serde_json::from_str::<T>(&payload) {
                    Ok(value) => return Ok((value, true)),
                    // A cached value that no longer parses (the wire type changed)
                    // is worse than no cache: drop it and refetch.
                    Err(err) => {
                        tracing::warn!(key = cache_key, error = %err, "discarding unreadable cache row");
                    }
                }
            }
        }

        let client = self.clone();
        let path = path.to_string();
        // Blocking TLS on a dedicated thread: this keeps the async reactor free
        // while BrickLink is slow, which is its normal state.
        let body = tokio::task::spawn_blocking(move || client.get_signed(&path))
            .await
            .map_err(|err| {
                tracing::error!(error = %err, "bricklink task panicked");
                ServiceError::Internal("The catalog lookup failed.".into())
            })??;

        let data = parse_envelope(&body)?;
        write_cache(pool, cache_key, &data).await?;
        let value = serde_json::from_value::<T>(data).map_err(|err| {
            tracing::error!(error = %err, key = cache_key, "unexpected bricklink payload shape");
            ServiceError::Internal("BrickLink returned something unexpected.".into())
        })?;
        Ok((value, false))
    }

    /// Perform the signed request. Blocking; call from `spawn_blocking`.
    fn get_signed(&self, path: &str) -> ApiResult<serde_json::Value> {
        let url = format!("{}/{path}", self.base_url);
        let oauth = self.authorization_header("GET", &url, &BTreeMap::new());

        let response = ureq::get(&url)
            .set("Authorization", &oauth)
            .set("Accept", "application/json")
            .timeout(std::time::Duration::from_secs(20))
            .call();

        match response {
            Ok(res) => res.into_json::<serde_json::Value>().map_err(|err| {
                tracing::error!(error = %err, "bricklink JSON decode failed");
                ServiceError::domain(
                    "bricklink_bad_response",
                    "BrickLink returned an unreadable answer.",
                    axum::http::StatusCode::BAD_GATEWAY,
                )
            }),
            // A 4xx/5xx still carries the envelope, and its `meta.message` is the
            // useful part ("INVALID_URI", "BAD_OAUTH_REQUEST", a rate-limit code).
            Err(ureq::Error::Status(code, res)) => {
                let body = res.into_json::<serde_json::Value>().ok();
                let meta = body.as_ref().and_then(|v| v.get("meta"));
                let upstream = meta
                    .and_then(|m| m.get("message"))
                    .and_then(|m| m.as_str())
                    .unwrap_or("unknown");
                tracing::warn!(status = code, upstream, "bricklink rejected the request");
                Err(upstream_error(upstream, http_status_for(code)))
            }
            Err(err) => {
                tracing::warn!(error = %err, "bricklink unreachable");
                Err(ServiceError::domain(
                    "bricklink_unreachable",
                    "BrickLink could not be reached.",
                    axum::http::StatusCode::BAD_GATEWAY,
                ))
            }
        }
    }
}

// -------------------------------------------------------------------- cache

async fn read_cache(pool: &sqlx::SqlitePool, key: &str) -> ApiResult<Option<String>> {
    let cutoff = chrono::Utc::now() - chrono::Duration::days(CACHE_TTL_DAYS);
    provider_cache::load(pool, CACHE_NAMESPACE, key, &cutoff.to_rfc3339()).await
}

async fn write_cache(
    pool: &sqlx::SqlitePool,
    key: &str,
    data: &serde_json::Value,
) -> ApiResult<()> {
    provider_cache::save(
        pool,
        CACHE_NAMESPACE,
        key,
        &data.to_string(),
        &chrono::Utc::now().to_rfc3339(),
    )
    .await
}
