//! BrickLink API client.
//!
//! BrickLink authenticates with **OAuth 1.0a** (HMAC-SHA1), which means every
//! request carries a signature computed over a canonical string. There is no
//! public OpenAPI document for the Store API, so the routes and payload shapes
//! here were confirmed against the live service (an unknown route answers
//! `meta.message = "INVALID_URI"`, a known one answers `"BAD_OAUTH_REQUEST"`).
//!
//! Three deliberate choices:
//!
//! * **Blocking HTTP (`ureq`) on `spawn_blocking`.** A TLS stack is a real memory
//!   cost and the deployment budget is 2 GiB; a handful of catalog lookups do not
//!   justify an async client. Calls never run on the async reactor.
//! * **Everything is cached in SQLite.** BrickLink rate-limits by the day and
//!   catalog facts barely change, so a cached row is answered without a request.
//! * **Absent credentials are not an error.** `BrickLink::from_env()` returns a
//!   client that reports itself unconfigured, and the UI falls back to manual
//!   entry. A tracker must not depend on a third party being reachable.
use std::collections::BTreeMap;

use base64::Engine as _;
use hmac::{Hmac, Mac};
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde::de::DeserializeOwned;
use sha1::Sha1;

use crate::error::{ApiResult, ServiceError};

/// BrickLink's base URL for the Store API, version 1.
const BASE_URL: &str = "https://api.bricklink.com/api/store/v1";

/// Overrides `BASE_URL` when set. Used for local development against a recorded
/// fixture, and by the end-to-end test that aims the client at a fake server:
/// the signature base string includes the URL, so this changes the signature too
/// — which is exactly what that fake server asserts.
const BASE_URL_ENV: &str = "BRICKLINK_BASE_URL";

/// RFC 3986 unreserved characters are `A-Za-z0-9-._~`; everything else must be
/// percent-encoded when building the signature base string. `NON_ALPHANUMERIC`
/// is stricter than the RFC (it also encodes `-._~`), so those three are
/// explicitly removed from the set below to match what BrickLink expects.
const ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// How long a cached catalog lookup stays usable. Sets do not change; this is
/// long on purpose and only exists so a corrected entry eventually refreshes.
pub const CACHE_TTL_DAYS: i64 = 30;

#[derive(Clone)]
pub struct BrickLink {
    consumer_key: String,
    consumer_secret: String,
    token_value: String,
    token_secret: String,
    /// Where requests go. A field rather than a global read at request time: two
    /// clients aimed at different hosts must be able to coexist in one process,
    /// which is exactly what the parallel test run does.
    base_url: String,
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

    /// Build the `Authorization: OAuth ...` header for a signed request.
    ///
    /// The OAuth 1.0a signature base string is:
    ///
    /// ```text
    /// METHOD & percent_encode(scheme://host/path) & percent_encode(sorted params)
    /// ```
    ///
    /// where params are the `oauth_*` values plus any query/form parameters,
    /// sorted by encoded key then encoded value, and the signing key is
    /// `percent_encode(consumer_secret) & percent_encode(token_secret)`.
    fn authorization_header(
        &self,
        method: &str,
        url: &str,
        query: &BTreeMap<String, String>,
    ) -> String {
        let oauth = self.oauth_params(query);
        let signature = self.sign(method, url, &oauth);

        let mut header = String::from("OAuth ");
        let mut parts: Vec<String> = oauth
            .iter()
            // `realm` is not part of the signature and BrickLink does not want it.
            .map(|(k, v)| format!("{}=\"{}\"", enc(k), enc(v)))
            .collect();
        parts.push(format!("oauth_signature=\"{}\"", enc(&signature)));
        header.push_str(&parts.join(", "));
        header
    }

    /// The `oauth_*` parameters, minus the signature, including any query args.
    fn oauth_params(&self, query: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        let mut params = BTreeMap::new();
        params.insert("oauth_consumer_key".into(), self.consumer_key.clone());
        params.insert("oauth_token".into(), self.token_value.clone());
        params.insert("oauth_nonce".into(), nonce());
        // Seconds since the epoch. BrickLink rejects a clock skew beyond a few
        // minutes, so this must be real time, not a counter.
        params.insert(
            "oauth_timestamp".into(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0)
                .to_string(),
        );
        // HMAC-SHA1 is the only signature method BrickLink documents.
        params.insert("oauth_signature_method".into(), "HMAC-SHA1".into());
        params.insert("oauth_version".into(), "1.0".into());
        for (k, v) in query {
            params.insert(k.clone(), v.clone());
        }
        params
    }

    fn sign(&self, method: &str, url: &str, params: &BTreeMap<String, String>) -> String {
        // Query parameters travel in the URL for BrickLink's Store API; they are
        // already folded into `params`, so the base string uses the bare URL.
        let base_url = url.split('?').next().unwrap_or(url);
        let normalized = params
            .iter()
            .map(|(k, v)| format!("{}={}", enc(k), enc(v)))
            .collect::<Vec<_>>()
            .join("&");

        let base = format!("{}&{}&{}", method, enc(base_url), enc(&normalized));
        let key = format!("{}&{}", enc(&self.consumer_secret), enc(&self.token_secret));

        let mut mac = <Hmac<Sha1> as Mac>::new_from_slice(key.as_bytes())
            .expect("HMAC accepts a key of any length");
        mac.update(base.as_bytes());
        base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes())
    }
}

/// Percent-encode per RFC 3986 / OAuth.
fn enc(value: &str) -> String {
    utf8_percent_encode(value, ENCODE_SET).to_string()
}

fn nonce() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

/// Reject input that cannot be a set number before spending a request on it.
fn validate_set_number(number: &str) -> ApiResult<()> {
    let ok = !number.is_empty()
        && number.len() <= 24
        && number
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-');
    if ok {
        Ok(())
    } else {
        Err(ServiceError::bad_request(
            "invalid_set_number",
            "A set number is letters and digits, like 10305.",
        ))
    }
}

/// Map an upstream status code to the one we answer with.
///
/// A 401 from BrickLink means OUR credentials are wrong, not the user's session —
/// never let that surface as a 401 the collector would read as "log in again".
fn http_status_for(code: u16) -> axum::http::StatusCode {
    use axum::http::StatusCode;
    match code {
        401 | 403 => StatusCode::BAD_GATEWAY,
        404 => StatusCode::NOT_FOUND,
        429 => StatusCode::TOO_MANY_REQUESTS,
        _ => StatusCode::BAD_GATEWAY,
    }
}

/// Build the error for an upstream failure named by `message`.
///
/// Both the HTTP-status path and the in-envelope path go through this, so one
/// failure yields one `code` however BrickLink frames it: a client switching on
/// `bricklink_invalid_uri` must not see `bricklink_error` merely because the
/// rejection arrived with a 200.
fn upstream_error(message: &str, status: axum::http::StatusCode) -> ServiceError {
    ServiceError::domain(
        &format!("bricklink_{}", message.to_lowercase()),
        describe_upstream(message),
        status,
    )
}

/// Turn BrickLink's `meta.message` into something a person can act on.
fn describe_upstream(message: &str) -> String {
    match message {
        "INVALID_URI" => "BrickLink does not know that lookup.".into(),
        "BAD_OAUTH_REQUEST" => "BrickLink rejected the API credentials.".into(),
        "INVALID_DATA" => "BrickLink did not recognise that set number.".into(),
        "RESOURCE_NOT_FOUND" => "BrickLink has no such set.".into(),
        // Worth naming explicitly: this is the failure a collector will actually
        // hit, and "try again tomorrow" is the correct advice.
        m if m.contains("RATE") || m.contains("LIMIT") => {
            "The BrickLink request limit is reached; try again later.".into()
        }
        other => format!("BrickLink said: {other}."),
    }
}

/// BrickLink wraps everything in `{"meta":{...},"data":...}`.
fn parse_envelope(body: &serde_json::Value) -> ApiResult<serde_json::Value> {
    let code = body
        .get("meta")
        .and_then(|m| m.get("code"))
        .and_then(|c| c.as_i64())
        .unwrap_or(0);
    if code != 200 && code != 201 && code != 204 {
        let message = body
            .get("meta")
            .and_then(|m| m.get("message"))
            .and_then(|m| m.as_str())
            .unwrap_or("unknown");
        let status = http_status_for(u16::try_from(code).unwrap_or(0));
        return Err(upstream_error(message, status));
    }
    Ok(body.get("data").cloned().unwrap_or(serde_json::Value::Null))
}

// ---------------------------------------------------------------- wire types

/// `/items/SET/{no}` — only the members used are declared; serde ignores the rest.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
struct SetItem {
    #[serde(default)]
    no: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    year_released: Option<i64>,
    #[serde(default)]
    category_id: i64,
    #[serde(default)]
    category_name: String,
}

/// One row of `/items/SET/{no}/subsets`. Fields are `default`ed because
/// BrickLink omits them for some item types (a minifig has no colour, for one).
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
struct SetSubset {
    #[serde(default)]
    item_type: String,
    #[serde(default)]
    item_no: String,
    #[serde(default)]
    item_name: String,
    #[serde(default)]
    color_name: String,
    #[serde(default)]
    quantity: i64,
    /// Counterparts and extra items are not part of the build; counting them
    /// would inflate the piece total.
    #[serde(default)]
    is_counterpart: bool,
    #[serde(default)]
    is_alternate: bool,
}

fn build_set_info(number: &str, item: SetItem, subsets: Vec<SetSubset>) -> SetInfo {
    let mut pieces = 0i64;
    let mut minifigs = 0i64;
    let mut rows = Vec::with_capacity(subsets.len());

    for row in subsets {
        // Alternates and counterparts are duplicates or spares: a set's piece
        // count is the primary build only.
        if row.is_counterpart || row.is_alternate {
            continue;
        }
        match row.item_type.as_str() {
            "PART" => pieces += row.quantity,
            "MINIFIG" => minifigs += row.quantity,
            // Instruction books, boxes, gear: not pieces.
            _ => continue,
        }
        rows.push(SubsetRow {
            item_type: row.item_type,
            item_no: row.item_no,
            item_name: row.item_name,
            color_name: row.color_name,
            quantity: row.quantity,
            is_counterpart: row.is_counterpart,
        });
    }

    SetInfo {
        set_number: if item.no.is_empty() {
            number.to_string()
        } else {
            item.no
        },
        name: item.name,
        category_id: item.category_id,
        category_name: item.category_name,
        year_released: item.year_released,
        piece_count: pieces,
        minifig_count: minifigs,
        distinct_parts: rows.len() as i64,
        subsets: rows,
        // Overwritten by `fetch_set`, which is the only caller that knows whether
        // a request was actually spent.
        from_cache: false,
    }
}

// -------------------------------------------------------------------- cache

async fn read_cache(pool: &sqlx::SqlitePool, key: &str) -> ApiResult<Option<String>> {
    let cutoff = chrono::Utc::now() - chrono::Duration::days(CACHE_TTL_DAYS);
    let row: Option<(String,)> = sqlx::query_as(
        "SELECT payload FROM bricklink_cache WHERE cache_key = ? AND fetched_at > ?",
    )
    .bind(key)
    .bind(cutoff.to_rfc3339())
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(p,)| p))
}

async fn write_cache(
    pool: &sqlx::SqlitePool,
    key: &str,
    data: &serde_json::Value,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO bricklink_cache (cache_key, payload, fetched_at) VALUES (?, ?, ?)
         ON CONFLICT (cache_key) DO UPDATE SET payload = excluded.payload,
                                               fetched_at = excluded.fetched_at",
    )
    .bind(key)
    .bind(data.to_string())
    .bind(chrono::Utc::now().to_rfc3339())
    .execute(pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client() -> BrickLink {
        BrickLink::new("ck", "cs", "tv", "ts", BASE_URL)
    }

    #[test]
    fn percent_encoding_follows_rfc3986_unreserved() {
        assert_eq!(enc("abc-._~123"), "abc-._~123");
        assert_eq!(enc("a b"), "a%20b");
        assert_eq!(enc("a/b"), "a%2Fb");
        assert_eq!(enc("a+b"), "a%2Bb");
        assert_eq!(enc("100%"), "100%25");
        assert_eq!(enc("€"), "%E2%82%AC");
    }

    #[test]
    fn debug_never_prints_secrets() {
        let rendered = format!("{:?}", client());
        assert!(
            !rendered.contains("cs"),
            "consumer secret leaked: {rendered}"
        );
        assert!(!rendered.contains("ts"), "token secret leaked: {rendered}");
        assert!(rendered.contains("configured"));
    }

    /// The publisher's own worked example for OAuth 1.0a (the "photos.example.net"
    /// vector), with a signature computed independently in Python. This is the
    /// check that actually proves the signer: it does not reuse `sign()`, so a
    /// mistake shared between the implementation and the test cannot hide.
    #[test]
    fn matches_the_published_oauth_vector() {
        let c = BrickLink::new(
            "dpf43f3p2l4k3l03",
            "kd94hf93k423kf44",
            "nnch734d00sl2jdk",
            "pfkkdhi9sl3r4s00",
            "http://photos.example.net",
        );
        let params: BTreeMap<String, String> = [
            ("file", "vacation.jpg"),
            ("size", "original"),
            ("oauth_consumer_key", "dpf43f3p2l4k3l03"),
            ("oauth_token", "nnch734d00sl2jdk"),
            ("oauth_signature_method", "HMAC-SHA1"),
            ("oauth_timestamp", "137131202"),
            ("oauth_nonce", "kllo9940pd9333jh"),
            ("oauth_version", "1.0"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();

        let signature = c.sign("GET", "http://photos.example.net/photos", &params);
        assert_eq!(
            signature, "kDZ/QyRRqthBY5Oo04eJkCmuuIk=",
            "signer disagrees with the published OAuth vector"
        );
    }

    #[test]
    fn authorization_header_has_every_required_parameter() {
        let header = client().authorization_header(
            "GET",
            "https://api.bricklink.com/api/store/v1/items/SET/10305",
            &BTreeMap::new(),
        );
        assert!(header.starts_with("OAuth "));
        for key in [
            "oauth_consumer_key",
            "oauth_token",
            "oauth_nonce",
            "oauth_timestamp",
            "oauth_signature_method",
            "oauth_version",
            "oauth_signature",
        ] {
            assert!(header.contains(key), "missing {key} in {header}");
        }
        assert!(header.contains("oauth_signature_method=\"HMAC-SHA1\""));
    }

    #[test]
    fn nonce_is_random_per_request() {
        assert_ne!(nonce(), nonce());
        assert_ne!(nonce(), nonce());
        assert_eq!(nonce().len(), 32, "16 random bytes as hex");
    }

    #[test]
    fn timestamp_is_real_unix_time() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            .to_string();
        let params = client().oauth_params(&BTreeMap::new());
        let stamp: u64 = params["oauth_timestamp"].parse().expect("numeric");
        assert!(
            stamp.abs_diff(now.parse::<u64>().unwrap()) < 5,
            "timestamp must be the real clock, not a counter"
        );
    }

    #[test]
    fn set_number_validation_rejects_junk() {
        assert!(validate_set_number("10305").is_ok());
        assert!(validate_set_number("75192-1").is_ok());
        assert!(validate_set_number("").is_err());
        assert!(validate_set_number("../../etc").is_err());
        assert!(validate_set_number("10305/../x").is_err());
        assert!(validate_set_number(&"9".repeat(25)).is_err());
    }

    #[test]
    fn unconfigured_client_reports_itself() {
        let c = BrickLink::new("", "", "", "", BASE_URL);
        assert!(!c.is_configured());
        assert!(client().is_configured());
    }

    fn subset(kind: &str, qty: i64, counterpart: bool, alternate: bool) -> SetSubset {
        SetSubset {
            item_type: kind.into(),
            item_no: "3001".into(),
            item_name: "Brick 2x4".into(),
            color_name: "Red".into(),
            quantity: qty,
            is_counterpart: counterpart,
            is_alternate: alternate,
        }
    }

    #[test]
    fn piece_count_sums_parts_only_and_skips_spares() {
        let item = SetItem {
            no: "10305".into(),
            name: "Lion Knights' Castle".into(),
            year_released: Some(2022),
            category_id: 65,
            category_name: "Castle".into(),
        };
        let info = build_set_info(
            "10305",
            item,
            vec![
                subset("PART", 500, false, false),
                subset("PART", 200, false, false),
                // A minifig counts as a minifig, not as pieces.
                subset("MINIFIG", 22, false, false),
                // Spares/alternates must not inflate the total.
                subset("PART", 999, true, false),
                subset("PART", 888, false, true),
                // A box or instructions book is not a piece.
                subset("BOOK", 5, false, false),
            ],
        );
        assert_eq!(info.piece_count, 700, "only primary PART rows count");
        assert_eq!(info.minifig_count, 22);
        assert_eq!(info.distinct_parts, 3, "two parts + one minifig row");
    }

    #[test]
    fn envelope_errors_are_surfaced_not_swallowed() {
        let body = serde_json::json!({
            "meta": {"code": 401, "message": "BAD_OAUTH_REQUEST"},
            "data": null
        });
        let err = parse_envelope(&body).unwrap_err();
        // Same code the HTTP-status path produces, so a client can switch on one
        // value regardless of how the rejection was framed.
        assert_eq!(err.code(), "bricklink_bad_oauth_request");
        assert_eq!(err.status(), axum::http::StatusCode::BAD_GATEWAY);
        assert!(err.message().contains("credentials"));

        let ok = serde_json::json!({"meta": {"code": 200}, "data": {"no": "10305"}});
        assert_eq!(parse_envelope(&ok).unwrap()["no"], "10305");
    }

    #[test]
    fn rate_limit_gets_actionable_advice() {
        assert!(describe_upstream("TOO_MANY_REQUESTS_RATE_LIMIT").contains("limit"));
        assert!(describe_upstream("RESOURCE_NOT_FOUND").contains("no such set"));
    }
}
