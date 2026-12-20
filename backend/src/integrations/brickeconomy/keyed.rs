//! BrickEconomy's keyed price API.
//!
//! BrickEconomy exposes set market values behind an `x-apikey` header:
//! `GET /v1/set/{set_number}?currency=EUR`. The key is optional; without it this
//! provider is unconfigured and other price sources continue normally.
use std::time::Duration;

use serde_json::Value;

use crate::error::{ApiResult, ServiceError};
use crate::integrations::http::BROWSER_UA;
use crate::integrations::model::{Quote, normalize_set_number};
use crate::integrations::pacing::Pacer;
use crate::integrations::traits::Provider;

pub const PROVIDER_ID: &str = "brickeconomy-api";
pub const PROVIDER_LABEL: &str = "BrickEconomy";

const DEFAULT_BASE_URL: &str = "https://www.brickeconomy.com/api/v1";
const BASE_URL_ENV: &str = "BRICKECONOMY_API_BASE_URL";
const API_KEY_ENV: &str = "BRICKECONOMY_API_KEY";

#[derive(Clone)]
pub struct BrickEconomyApi {
    api_key: String,
    base_url: String,
    pacer: Pacer,
}

impl std::fmt::Debug for BrickEconomyApi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrickEconomyApi")
            .field("api_key", &"<redacted>")
            .field("configured", &self.configured())
            .finish()
    }
}

impl BrickEconomyApi {
    pub fn from_env() -> Self {
        Self::new(
            std::env::var(API_KEY_ENV).unwrap_or_default().trim(),
            std::env::var(BASE_URL_ENV).unwrap_or_else(|_| DEFAULT_BASE_URL.to_string()),
        )
    }

    pub fn new(api_key: impl Into<String>, base_url: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into().trim().to_string(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            pacer: Pacer::new(100),
        }
    }

    pub fn with_gap(mut self, gap_ms: u64) -> Self {
        self.pacer = Pacer::new(gap_ms);
        self
    }

    fn has_key(&self) -> bool {
        !self.api_key.is_empty()
    }

    fn fetch_set(&self, normalized_set_number: &str) -> ApiResult<Option<Value>> {
        if !self.has_key() {
            return Err(ServiceError::domain(
                "price_unavailable",
                "The BrickEconomy API key is not configured.",
                axum::http::StatusCode::BAD_GATEWAY,
            ));
        }
        if !self.pacer.wait() {
            return Err(ServiceError::domain(
                "price_rate_limited",
                "BrickEconomy is rate-limiting lookups. Try again later.",
                axum::http::StatusCode::TOO_MANY_REQUESTS,
            ));
        }

        let url = format!(
            "{}/set/{}?currency=EUR",
            self.base_url, normalized_set_number
        );
        let response = ureq::get(&url)
            .set("x-apikey", &self.api_key)
            .set("Accept", "application/json")
            .set("User-Agent", BROWSER_UA)
            .timeout(Duration::from_secs(20))
            .call();

        let response = match response {
            Ok(response) => response,
            Err(ureq::Error::Status(404, _)) => return Ok(None),
            Err(ureq::Error::Status(401 | 403, _)) => {
                tracing::warn!("BrickEconomy rejected the API key");
                return Err(ServiceError::domain(
                    "price_unavailable",
                    "BrickEconomy rejected the API key; check BRICKECONOMY_API_KEY.",
                    axum::http::StatusCode::BAD_GATEWAY,
                ));
            }
            Err(ureq::Error::Status(429, _)) => {
                tracing::warn!("BrickEconomy rate-limited the request");
                self.pacer.cooldown(Duration::from_secs(60));
                return Err(ServiceError::domain(
                    "price_rate_limited",
                    "BrickEconomy is rate-limiting lookups. Try again later.",
                    axum::http::StatusCode::TOO_MANY_REQUESTS,
                ));
            }
            Err(ureq::Error::Status(code, _)) => {
                tracing::warn!(status = code, "BrickEconomy API answered with an error");
                return Err(ServiceError::domain(
                    "price_unavailable",
                    "BrickEconomy could not be read.",
                    axum::http::StatusCode::BAD_GATEWAY,
                ));
            }
            Err(err) => {
                tracing::warn!(error = %err, "BrickEconomy API unreachable");
                return Err(ServiceError::domain(
                    "price_unreachable",
                    "BrickEconomy could not be reached.",
                    axum::http::StatusCode::BAD_GATEWAY,
                ));
            }
        };

        let body = response.into_string().map_err(|err| {
            tracing::warn!(error = %err, "BrickEconomy API returned unreadable text");
            ServiceError::domain(
                "price_bad_response",
                "BrickEconomy returned an unreadable response.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        })?;
        let value: Value = serde_json::from_str(&body).map_err(|err| {
            tracing::warn!(error = %err, "BrickEconomy API returned invalid JSON");
            ServiceError::domain(
                "price_bad_response",
                "BrickEconomy returned an unreadable response.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        })?;

        if let Some(error) = value
            .get("error")
            .and_then(Value::as_str)
            .or_else(|| value.get("message").and_then(Value::as_str))
        {
            let lower = error.to_ascii_lowercase();
            if lower.contains("rate") || lower.contains("limit") || lower.contains("quota") {
                tracing::warn!(%error, "BrickEconomy rate-limited the request");
                self.pacer.cooldown(Duration::from_secs(60));
                return Err(ServiceError::domain(
                    "price_rate_limited",
                    "BrickEconomy is rate-limiting lookups. Try again later.",
                    axum::http::StatusCode::TOO_MANY_REQUESTS,
                ));
            }
            if lower.contains("api key") || lower.contains("apikey") || lower.contains("unauthorized") {
                tracing::warn!(%error, "BrickEconomy rejected the API key");
                return Err(ServiceError::domain(
                    "price_unavailable",
                    "BrickEconomy rejected the API key; check BRICKECONOMY_API_KEY.",
                    axum::http::StatusCode::BAD_GATEWAY,
                ));
            }
            tracing::warn!(%error, "BrickEconomy API reported an error");
            return Err(ServiceError::domain(
                "price_unavailable",
                "BrickEconomy could not be read.",
                axum::http::StatusCode::BAD_GATEWAY,
            ));
        }

        Ok(Some(value))
    }
}

impl Provider for BrickEconomyApi {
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
        self.has_key()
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
        let Some(value) = self.fetch_set(&normalized)? else {
            return Err(ServiceError::not_found(
                "price_not_found",
                "That set is not on BrickEconomy.",
            ));
        };
        let data = value.get("data").unwrap_or(&value);
        if let Some(currency) = data.get("currency").and_then(Value::as_str) {
            if !currency.trim().eq_ignore_ascii_case("EUR") {
                return Err(ServiceError::domain(
                    "price_unavailable",
                    "BrickEconomy returned a non-EUR quote.",
                    axum::http::StatusCode::BAD_GATEWAY,
                ));
            }
        }
        let sealed = data
            .get("current_value_new")
            .and_then(parse_price_cents)
            .filter(|cents| *cents > 0);
        let opened = data
            .get("current_value_used")
            .and_then(parse_price_cents)
            .filter(|cents| *cents > 0);
        let intro = data
            .get("retail_price_eu")
            .and_then(parse_price_cents)
            .filter(|cents| *cents > 0);
        let mut quote = Quote {
            intro_cents: intro,
            ..Quote::default()
        };
        quote.add(PROVIDER_ID, PROVIDER_LABEL, sealed, opened);
        Ok(quote)
    }
}

fn parse_price_cents(value: &Value) -> Option<i64> {
    match value {
        Value::String(text) => parse_decimal_cents(text),
        Value::Number(number) => parse_decimal_cents(&number.to_string()),
        _ => None,
    }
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
