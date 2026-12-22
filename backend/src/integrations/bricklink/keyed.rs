//! BrickLink's official keyed API: price guide (OAuth 1.0a).
//!
//! BrickLink only exposes its market price guide through the Store API, which
//! signs every request with OAuth 1.0a (HMAC-SHA1). Credentials are optional:
//! without all four parts this provider is unconfigured and the price chain
//! falls back to BrickOwl/public sources.
use std::collections::BTreeMap;
use std::time::Duration;

use base64::Engine as _;
use hmac::{Hmac, Mac};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value;
use sha1::Sha1;

use crate::error::{ApiResult, ServiceError};
use crate::integrations::http::{BROWSER_UA, transport_kind};
use crate::integrations::model::{Quote, normalize_set_number};
use crate::integrations::pacing::Pacer;
use crate::integrations::settings::ProviderSettings;
use crate::integrations::traits::Provider;

pub const PROVIDER_ID: &str = "bricklink-api";
pub const PROVIDER_LABEL: &str = "BrickLink";

const DEFAULT_BASE_URL: &str = "https://api.bricklink.com/api/store/v1";

/// RFC 3986 unreserved characters, used for both URL query values and OAuth
/// percent encoding.
const ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

#[derive(Clone)]
pub struct BrickLinkApi {
    consumer_key: String,
    consumer_secret: String,
    token_value: String,
    token_secret: String,
    base_url: String,
    pacer: Pacer,
}

impl std::fmt::Debug for BrickLinkApi {
    /// Never print credentials through `{:?}`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrickLinkApi")
            .field("consumer_key", &"<redacted>")
            .field("configured", &self.configured())
            .finish()
    }
}

impl BrickLinkApi {
    pub fn from_env() -> Self {
        Self::from_settings(&ProviderSettings::from_env())
    }

    pub fn from_settings(settings: &ProviderSettings) -> Self {
        let base_url = settings
            .bricklink_api_base_url
            .clone()
            .unwrap_or_else(|| DEFAULT_BASE_URL.to_string());
        Self::new(
            settings.bricklink_consumer_key.clone(),
            settings.bricklink_consumer_secret.clone(),
            settings.bricklink_token_value.clone(),
            settings.bricklink_token_secret.clone(),
            base_url,
        )
    }

    pub fn new(
        consumer_key: impl Into<String>,
        consumer_secret: impl Into<String>,
        token_value: impl Into<String>,
        token_secret: impl Into<String>,
        base_url: impl Into<String>,
    ) -> Self {
        Self {
            consumer_key: consumer_key.into().trim().to_string(),
            consumer_secret: consumer_secret.into().trim().to_string(),
            token_value: token_value.into().trim().to_string(),
            token_secret: token_secret.into().trim().to_string(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            pacer: Pacer::new(100),
        }
    }

    pub fn with_gap(mut self, gap_ms: u64) -> Self {
        self.pacer = Pacer::new(gap_ms);
        self
    }

    fn has_credentials(&self) -> bool {
        !self.consumer_key.is_empty()
            && !self.consumer_secret.is_empty()
            && !self.token_value.is_empty()
            && !self.token_secret.is_empty()
    }

    fn oauth_params(&self, query: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        let mut params = BTreeMap::new();
        params.insert("oauth_consumer_key".into(), self.consumer_key.clone());
        params.insert("oauth_token".into(), self.token_value.clone());
        params.insert("oauth_nonce".into(), nonce());
        params.insert(
            "oauth_timestamp".into(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_secs())
                .unwrap_or(0)
                .to_string(),
        );
        params.insert("oauth_signature_method".into(), "HMAC-SHA1".into());
        params.insert("oauth_version".into(), "1.0".into());
        for (key, value) in query {
            params.insert(key.clone(), value.clone());
        }
        params
    }

    fn sign(&self, method: &str, url: &str, params: &BTreeMap<String, String>) -> String {
        let normalized = params
            .iter()
            .map(|(key, value)| format!("{}={}", enc(key), enc(value)))
            .collect::<Vec<_>>()
            .join("&");
        let bare_url = url.split('?').next().unwrap_or(url);
        let base = format!("{}&{}&{}", method, enc(bare_url), enc(&normalized));
        let key = format!(
            "{}&{}",
            enc(&self.consumer_secret),
            enc(&self.token_secret)
        );
        let mut mac = <Hmac<Sha1> as Mac>::new_from_slice(key.as_bytes())
            .expect("HMAC accepts a key of any length");
        mac.update(base.as_bytes());
        base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes())
    }

    fn authorization_header(
        &self,
        method: &str,
        url: &str,
        query: &BTreeMap<String, String>,
    ) -> String {
        let signed = self.oauth_params(query);
        let signature = self.sign(method, url, &signed);
        let mut parts: Vec<String> = signed
            .iter()
            .filter(|(key, _)| key.starts_with("oauth_"))
            .map(|(key, value)| format!("{}=\"{}\"", enc(key), enc(value)))
            .collect();
        parts.push(format!("oauth_signature=\"{}\"", enc(&signature)));
        format!("OAuth {}", parts.join(", "))
    }

    fn fetch_condition(&self, set_number: &str, condition: &str) -> ApiResult<Option<i64>> {
        if !self.has_credentials() {
            return Err(ServiceError::domain(
                "price_unavailable",
                "The BrickLink API credentials are not configured.",
                axum::http::StatusCode::BAD_GATEWAY,
            ));
        }
        if !self.pacer.wait() {
            return Err(ServiceError::domain(
                "price_rate_limited",
                "BrickLink is rate-limiting lookups. Try again later.",
                axum::http::StatusCode::TOO_MANY_REQUESTS,
            ));
        }

        let mut query: BTreeMap<String, String> = BTreeMap::new();
        query.insert("guide_type".into(), "sold".into());
        query.insert("new_or_used".into(), condition.to_string());
        query.insert("currency_code".into(), "EUR".into());
        let query_string = query
            .iter()
            .map(|(key, value)| format!("{}={}", enc(key), enc(value)))
            .collect::<Vec<_>>()
            .join("&");
        let url = format!(
            "{}/items/SET/{}/price?{query_string}",
            self.base_url,
            enc(set_number)
        );
        let authorization = self.authorization_header("GET", &url, &query);

        let response = ureq::get(&url)
            .set("Authorization", &authorization)
            .set("Accept", "application/json")
            .set("User-Agent", BROWSER_UA)
            .timeout(Duration::from_secs(20))
            .call();

        let response = match response {
            Ok(response) => response,
            Err(ureq::Error::Status(404, _)) => return Ok(None),
            Err(ureq::Error::Status(401 | 403, _)) => {
                tracing::warn!("BrickLink rejected the API credentials");
                return Err(ServiceError::domain(
                    "price_unavailable",
                    "BrickLink rejected the API credentials; check BRICKLINK_CONSUMER_KEY, \
                     BRICKLINK_CONSUMER_SECRET, BRICKLINK_TOKEN_VALUE and BRICKLINK_TOKEN_SECRET.",
                    axum::http::StatusCode::BAD_GATEWAY,
                ));
            }
            Err(ureq::Error::Status(429, _)) => {
                tracing::warn!("BrickLink API rate-limited the request");
                self.pacer.cooldown(Duration::from_secs(60));
                return Err(ServiceError::domain(
                    "price_rate_limited",
                    "BrickLink is rate-limiting lookups. Try again later.",
                    axum::http::StatusCode::TOO_MANY_REQUESTS,
                ));
            }
            Err(ureq::Error::Status(code, _)) => {
                tracing::warn!(status = code, "BrickLink API answered with an error");
                return Err(ServiceError::domain(
                    "price_unavailable",
                    "BrickLink could not be read.",
                    axum::http::StatusCode::BAD_GATEWAY,
                ));
            }
            Err(err) => {
                tracing::warn!(error = %transport_kind(&err), "BrickLink API unreachable");
                return Err(ServiceError::domain(
                    "price_unreachable",
                    "BrickLink could not be reached.",
                    axum::http::StatusCode::BAD_GATEWAY,
                ));
            }
        };

        let body = response.into_string().map_err(|err| {
            tracing::warn!(error = %err, "BrickLink API returned unreadable text");
            ServiceError::domain(
                "price_bad_response",
                "BrickLink returned an unreadable response.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        })?;
        let value: Value = serde_json::from_str(&body).map_err(|err| {
            tracing::warn!(error = %err, "BrickLink API returned invalid JSON");
            ServiceError::domain(
                "price_bad_response",
                "BrickLink returned an unreadable response.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        })?;

        if let Some(meta) = value.get("meta") {
            let code = meta.get("code").and_then(Value::as_i64).unwrap_or(200);
            if code != 200 && code != 201 {
                let message = meta
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown");
                if code == 404 || message.eq_ignore_ascii_case("RESOURCE_NOT_FOUND") {
                    return Ok(None);
                }
                if code == 401
                    || code == 403
                    || message.eq_ignore_ascii_case("BAD_OAUTH_REQUEST")
                {
                    tracing::warn!(message, "BrickLink rejected the API credentials");
                    return Err(ServiceError::domain(
                        "price_unavailable",
                        "BrickLink rejected the API credentials; check the BRICKLINK_* variables.",
                        axum::http::StatusCode::BAD_GATEWAY,
                    ));
                }
                if code == 429
                    || message.to_ascii_uppercase().contains("RATE")
                    || message.to_ascii_uppercase().contains("LIMIT")
                {
                    tracing::warn!(message, "BrickLink API rate-limited the request");
                    self.pacer.cooldown(Duration::from_secs(60));
                    return Err(ServiceError::domain(
                        "price_rate_limited",
                        "BrickLink is rate-limiting lookups. Try again later.",
                        axum::http::StatusCode::TOO_MANY_REQUESTS,
                    ));
                }
                tracing::warn!(code, message, "BrickLink API reported an error");
                return Err(ServiceError::domain(
                    "price_unavailable",
                    "BrickLink could not be read.",
                    axum::http::StatusCode::BAD_GATEWAY,
                ));
            }
        }

        let data = value.get("data").unwrap_or(&value);
        let guide = data
            .as_array()
            .and_then(|rows| rows.first())
            .unwrap_or(data);
        let guide = guide.get("price_guide").unwrap_or(guide);
        for key in ["avg_price", "qty_avg_price"] {
            if let Some(cents) = guide.get(key).and_then(parse_price_cents)
                && cents > 0 {
                    return Ok(Some(cents));
                }
        }
        Ok(None)
    }
}

impl Provider for BrickLinkApi {
    fn id(&self) -> &'static str {
        PROVIDER_ID
    }

    fn label(&self) -> &'static str {
        PROVIDER_LABEL
    }

    fn priority(&self) -> u8 {
        0
    }

    fn configured(&self) -> bool {
        self.has_credentials()
    }

    fn requires_credentials(&self) -> bool {
        true
    }

    fn supports_prices(&self) -> bool {
        true
    }

    fn fetch_quote(&self, normalized_set_number: &str, _set_name: &str) -> ApiResult<Quote> {
        let normalized = normalize_set_number(normalized_set_number).ok_or_else(|| {
            ServiceError::bad_request(
                "invalid_set_number",
                "A set number is letters and digits, like 10305.",
            )
        })?;
        let sealed = self.fetch_condition(&normalized, "N")?;
        let opened = self.fetch_condition(&normalized, "U")?;
        let mut quote = Quote::default();
        quote.add(PROVIDER_ID, PROVIDER_LABEL, sealed, opened);
        Ok(quote)
    }
}

fn enc(value: &str) -> String {
    utf8_percent_encode(value, ENCODE_SET).to_string()
}

fn nonce() -> String {
    use rand::RngCore;
    let mut bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

fn parse_price_cents(value: &Value) -> Option<i64> {
    let raw = match value {
        Value::String(text) => text.as_str(),
        Value::Number(number) => return parse_decimal_cents(&number.to_string()),
        _ => return None,
    };
    parse_decimal_cents(raw)
}

fn parse_decimal_cents(raw: &str) -> Option<i64> {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|ch| ch.is_ascii_digit() || *ch == '.' || *ch == ',' || *ch == '-')
        .collect();
    if cleaned.is_empty() || cleaned.starts_with('-') {
        return None;
    }
    let (whole_text, frac_text) = match cleaned.rfind(['.', ',']) {
        Some(index) => (&cleaned[..index], &cleaned[index + 1..]),
        None => (cleaned.as_str(), ""),
    };
    let whole_digits: String = whole_text.chars().filter(char::is_ascii_digit).collect();
    if whole_digits.is_empty() {
        return None;
    }
    let whole: i64 = whole_digits.parse().ok()?;
    let frac_digits: String = frac_text.chars().filter(char::is_ascii_digit).collect();
    let frac_cents = match frac_digits.len() {
        0 => 0,
        1 => frac_digits.parse::<i64>().ok()? * 10,
        2 => frac_digits.parse::<i64>().ok()?,
        _ => {
            let first_two: i64 = frac_digits[..2].parse().ok()?;
            let third = frac_digits.as_bytes()[2] - b'0';
            first_two + i64::from(third >= 5)
        }
    };
    whole.checked_mul(100)?.checked_add(frac_cents)
}
