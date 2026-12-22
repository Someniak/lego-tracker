//! Rebrickable's keyed API: catalog set facts.
//!
//! Rebrickable needs an API key, sent as `Authorization: key <key>`. The key is
//! optional: when it is absent this provider reports `configured = false` and
//! the registry falls back to the public Brickset page.
use std::time::Duration;

use serde_json::Value;

use crate::error::{ApiResult, ServiceError};
use crate::integrations::http::{BROWSER_UA, redact_url, transport_kind};
use crate::integrations::model::{SetPage, normalize_set_number};
use crate::integrations::pacing::Pacer;
use crate::integrations::settings::ProviderSettings;
use crate::integrations::traits::Provider;

const DEFAULT_BASE_URL: &str = "https://rebrickable.com/api/v3";

#[derive(Clone)]
pub struct Rebrickable {
    api_key: String,
    base_url: String,
    pacer: Pacer,
}

impl Rebrickable {
    pub fn from_env() -> Self {
        Self::from_settings(&ProviderSettings::from_env())
    }

    pub fn from_settings(settings: &ProviderSettings) -> Self {
        Self::new(
            settings.rebrickable_api_key.clone(),
            settings
                .rebrickable_api_base_url
                .clone()
                .unwrap_or_else(|| DEFAULT_BASE_URL.to_string()),
        )
    }

    pub fn new(api_key: impl Into<String>, base_url: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into().trim().to_string(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            // Keyed API calls are cheap but still paced so one lookup's theme
            // and minifig calls do not fire at the same instant.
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

    fn get_json(&self, path: &str) -> ApiResult<Option<Value>> {
        if !self.has_key() {
            return Err(ServiceError::domain(
                "catalog_unavailable",
                "The Rebrickable API key is not configured.",
                axum::http::StatusCode::BAD_GATEWAY,
            ));
        }
        self.pacer.wait();
        let url = format!("{}{}", self.base_url, path);
        let safe_url = redact_url(&url);
        let response = ureq::get(&url)
            .set("Authorization", &format!("key {}", self.api_key))
            .set("Accept", "application/json")
            .set("User-Agent", BROWSER_UA)
            .timeout(Duration::from_secs(20))
            .call();

        let response = match response {
            Ok(res) => res,
            Err(ureq::Error::Status(404, _)) => return Ok(None),
            Err(ureq::Error::Status(401 | 403, _)) => {
                tracing::warn!(%safe_url, "Rebrickable rejected the API key");
                return Err(ServiceError::domain(
                    "catalog_unavailable",
                    "The Rebrickable API key was rejected; check REBRICKABLE_API_KEY.",
                    axum::http::StatusCode::BAD_GATEWAY,
                ));
            }
            Err(ureq::Error::Status(429, _)) => {
                tracing::warn!(%safe_url, "Rebrickable rate-limited the request");
                return Err(ServiceError::domain(
                    "catalog_rate_limited",
                    "Rebrickable is rate-limiting lookups. Try again shortly.",
                    axum::http::StatusCode::TOO_MANY_REQUESTS,
                ));
            }
            Err(ureq::Error::Status(code, _)) => {
                tracing::warn!(status = code, %safe_url, "Rebrickable answered with an error");
                return Err(ServiceError::domain(
                    "catalog_unavailable",
                    "The Rebrickable catalog could not be reached.",
                    axum::http::StatusCode::BAD_GATEWAY,
                ));
            }
            Err(err) => {
                tracing::warn!(
                    error = %transport_kind(&err),
                    %safe_url,
                    "Rebrickable unreachable"
                );
                return Err(ServiceError::domain(
                    "catalog_unreachable",
                    "The Rebrickable catalog could not be reached.",
                    axum::http::StatusCode::BAD_GATEWAY,
                ));
            }
        };

        let body = response.into_string().map_err(|err| {
            tracing::warn!(error = %err, %safe_url, "Rebrickable returned unreadable text");
            ServiceError::domain(
                "catalog_bad_response",
                "The Rebrickable catalog returned an unreadable response.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        })?;
        let value: Value = serde_json::from_str(&body).map_err(|err| {
            tracing::warn!(error = %err, %safe_url, "Rebrickable returned invalid JSON");
            ServiceError::domain(
                "catalog_bad_response",
                "The Rebrickable catalog returned an unreadable response.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        })?;
        Ok(Some(value))
    }

    fn theme_name(&self, theme_id: Option<i64>) -> Option<String> {
        let id = theme_id?;
        match self.get_json(&format!("/lego/themes/{id}/")) {
            Ok(Some(value)) => value
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_string),
            Ok(None) => None,
            Err(err) => {
                tracing::debug!(code = err.code(), theme_id = id, "theme lookup skipped");
                None
            }
        }
    }

    fn minifig_count(&self, set_number: &str) -> i64 {
        match self.get_json(&format!("/lego/sets/{set_number}/minifigs/")) {
            Ok(Some(value)) => value
                .get("results")
                .and_then(Value::as_array)
                .map(|rows| {
                    rows.iter()
                        .filter_map(|row| row.get("quantity").and_then(Value::as_i64))
                        .sum()
                })
                .unwrap_or(0),
            Ok(None) => 0,
            Err(err) => {
                tracing::debug!(
                    code = err.code(),
                    set = set_number,
                    "minifig lookup skipped"
                );
                0
            }
        }
    }
}

impl Provider for Rebrickable {
    fn id(&self) -> &'static str {
        "rebrickable-api"
    }

    fn label(&self) -> &'static str {
        "Rebrickable"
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

    fn supports_catalog(&self) -> bool {
        true
    }

    fn fetch_set(&self, normalized_set_number: &str) -> ApiResult<SetPage> {
        let number = normalize_set_number(normalized_set_number).ok_or_else(|| {
            ServiceError::bad_request(
                "invalid_set_number",
                "A set number is letters and digits, like 10305.",
            )
        })?;
        let Some(value) = self.get_json(&format!("/lego/sets/{number}/"))? else {
            return Err(ServiceError::not_found(
                "set_not_found",
                "That set number is not in the catalog.",
            ));
        };

        let name = value
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ServiceError::domain(
                    "catalog_bad_response",
                    "The Rebrickable catalog returned a set without a name.",
                    axum::http::StatusCode::BAD_GATEWAY,
                )
            })?
            .to_string();
        let theme_id = value.get("theme_id").and_then(Value::as_i64);
        let theme = self.theme_name(theme_id).unwrap_or_default();
        let minifig_count = self.minifig_count(&number);

        Ok(SetPage {
            set_number: value
                .get("set_num")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(&number)
                .to_string(),
            name,
            theme,
            theme_group: String::new(),
            subtheme: String::new(),
            year_released: value.get("year").and_then(Value::as_i64),
            piece_count: value.get("num_parts").and_then(Value::as_i64),
            minifig_count: Some(minifig_count),
            retail_price_cents: None,
            retail_currency: "EUR".to_string(),
            value_new_cents: None,
            value_used_cents: None,
            retail_is_estimate: false,
            image_url: value
                .get("set_img_url")
                .and_then(Value::as_str)
                .map(str::to_string),
        })
    }
}
