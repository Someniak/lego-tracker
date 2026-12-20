//! Brickset's keyed API for set metadata and RRP.
//!
//! The API returns JSON rather than the public page's `<dl>`, so it removes the
//! HTML-parser fragility for set facts. Current New/Used market values still
//! come from the public price sources/service providers; this provider only
//! supplies catalog facts.
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Value, json};

use crate::error::{ApiResult, ServiceError};
use crate::integrations::http::BROWSER_UA;
use crate::integrations::model::{Quote, SetPage, normalize_set_number};
use crate::integrations::pacing::Pacer;
use crate::integrations::traits::Provider;

const DEFAULT_BASE_URL: &str = "https://brickset.com/api/v3.asmx";
const BASE_URL_ENV: &str = "BRICKSET_API_BASE_URL";
const API_KEY_ENV: &str = "BRICKSET_API_KEY";
const API_KEYS_ENV: &str = "BRICKSET_API_KEYS";
/// A key that hit its API limit is skipped for a while before being retried.
const KEY_LIMIT_COOLDOWN: Duration = Duration::from_secs(60 * 60);

struct KeySlot {
    key: String,
    cooling_until: Option<Instant>,
}

struct KeyPoolState {
    next: usize,
    slots: Vec<KeySlot>,
}

#[derive(Clone)]
pub struct BricksetApi {
    pool: Arc<Mutex<KeyPoolState>>,
    base_url: String,
    pacer: Pacer,
}

impl BricksetApi {
    pub fn from_env() -> Self {
        let mut keys = Vec::new();
        for var in [API_KEY_ENV, API_KEYS_ENV] {
            let Ok(raw) = std::env::var(var) else {
                continue;
            };
            for part in raw.split(',') {
                let key = part.trim();
                if !key.is_empty() && !keys.iter().any(|seen| seen == key) {
                    keys.push(key.to_string());
                }
            }
        }
        Self::with_keys(
            keys,
            std::env::var(BASE_URL_ENV).unwrap_or_else(|_| DEFAULT_BASE_URL.to_string()),
        )
    }

    pub fn new(api_key: impl Into<String>, base_url: impl Into<String>) -> Self {
        Self::with_keys([api_key.into()], base_url)
    }

    /// Build a client pooling several Brickset API keys. Empty and duplicate
    /// keys are ignored; requests rotate through the pool and skip a key that
    /// reached its API limit.
    pub fn with_keys(
        keys: impl IntoIterator<Item = String>,
        base_url: impl Into<String>,
    ) -> Self {
        let mut slots: Vec<KeySlot> = Vec::new();
        for key in keys {
            let key = key.trim().to_string();
            if key.is_empty() || slots.iter().any(|slot| slot.key == key) {
                continue;
            }
            slots.push(KeySlot {
                key,
                cooling_until: None,
            });
        }
        Self {
            pool: Arc::new(Mutex::new(KeyPoolState { next: 0, slots })),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            pacer: Pacer::new(100),
        }
    }

    pub fn with_gap(mut self, gap_ms: u64) -> Self {
        self.pacer = Pacer::new(gap_ms);
        self
    }

    fn pool_len(&self) -> usize {
        self.pool
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .slots
            .len()
    }

    fn next_key(&self) -> Option<(usize, String)> {
        let mut state = self
            .pool
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let len = state.slots.len();
        if len == 0 {
            return None;
        }
        let now = Instant::now();
        for offset in 0..len {
            let index = (state.next + offset) % len;
            let cooling = state.slots[index]
                .cooling_until
                .is_some_and(|until| until > now);
            if !cooling {
                state.next = (index + 1) % len;
                return Some((index, state.slots[index].key.clone()));
            }
        }
        None
    }

    fn cool_key(&self, index: usize) {
        let mut state = self
            .pool
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(slot) = state.slots.get_mut(index) {
            slot.cooling_until = Some(Instant::now() + KEY_LIMIT_COOLDOWN);
        }
    }

    fn fetch_sets(&self, bare_number: &str) -> ApiResult<Value> {
        if !self.configured() {
            return Err(ServiceError::domain(
                "catalog_unavailable",
                "The Brickset API key is not configured.",
                axum::http::StatusCode::BAD_GATEWAY,
            ));
        }
        let params = json!({ "setNumber": bare_number }).to_string();
        let encode = |s: &str| utf8_percent_encode(s, NON_ALPHANUMERIC).to_string();
        let attempts = self.pool_len();
        let mut last_error: Option<ServiceError> = None;

        for _ in 0..attempts {
            let Some((slot_index, api_key)) = self.next_key() else {
                break;
            };
            self.pacer.wait();
            let url = format!(
                "{}/getSets?apiKey={}&userHash=&params={}",
                self.base_url,
                encode(&api_key),
                encode(&params)
            );

            let response = match ureq::get(&url)
                .set("Accept", "application/json")
                .set("User-Agent", BROWSER_UA)
                .timeout(Duration::from_secs(20))
                .call()
            {
                Ok(res) => res,
                Err(ureq::Error::Status(401 | 403, _)) => {
                    self.cool_key(slot_index);
                    tracing::warn!("Brickset rejected a pooled API key; trying next");
                    last_error = Some(ServiceError::domain(
                        "catalog_unavailable",
                        "The Brickset API keys were rejected; check BRICKSET_API_KEY / BRICKSET_API_KEYS.",
                        axum::http::StatusCode::BAD_GATEWAY,
                    ));
                    continue;
                }
                Err(ureq::Error::Status(429, _)) => {
                    self.cool_key(slot_index);
                    tracing::warn!("Brickset API key rate-limited; trying next pooled key");
                    last_error = Some(rate_limited_error());
                    continue;
                }
                Err(ureq::Error::Status(code, _)) => {
                    tracing::warn!(status = code, "Brickset API answered with an error");
                    return Err(ServiceError::domain(
                        "catalog_unavailable",
                        "The Brickset API could not be reached.",
                        axum::http::StatusCode::BAD_GATEWAY,
                    ));
                }
                Err(err) => {
                    tracing::warn!(error = %err, "Brickset API unreachable");
                    return Err(ServiceError::domain(
                        "catalog_unreachable",
                        "The Brickset API could not be reached.",
                        axum::http::StatusCode::BAD_GATEWAY,
                    ));
                }
            };

            let body = response.into_string().map_err(|err| {
                tracing::warn!(error = %err, "Brickset API returned unreadable text");
                ServiceError::domain(
                    "catalog_bad_response",
                    "The Brickset API returned an unreadable response.",
                    axum::http::StatusCode::BAD_GATEWAY,
                )
            })?;
            let value: Value = serde_json::from_str(&body).map_err(|err| {
                tracing::warn!(error = %err, "Brickset API returned invalid JSON");
                ServiceError::domain(
                    "catalog_bad_response",
                    "The Brickset API returned an unreadable response.",
                    axum::http::StatusCode::BAD_GATEWAY,
                )
            })?;

            if let Some(status) = value.get("status").and_then(Value::as_str) {
                if !status.eq_ignore_ascii_case("success") {
                    let message = value
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("Brickset API request failed");
                    let lower = message.to_ascii_lowercase();
                    if lower.contains("limit")
                        || lower.contains("quota")
                        || lower.contains("exceeded")
                    {
                        self.cool_key(slot_index);
                        tracing::warn!("Brickset API key reached its limit; trying next pooled key");
                        last_error = Some(rate_limited_error());
                        continue;
                    }
                    if lower.contains("key")
                        || lower.contains("auth")
                        || lower.contains("token")
                    {
                        self.cool_key(slot_index);
                        tracing::warn!("Brickset API rejected a pooled key; trying next");
                        last_error = Some(ServiceError::domain(
                            "catalog_unavailable",
                            "The Brickset API keys were rejected; check BRICKSET_API_KEY / BRICKSET_API_KEYS.",
                            axum::http::StatusCode::BAD_GATEWAY,
                        ));
                        continue;
                    }
                    return Err(ServiceError::domain(
                        "catalog_unavailable",
                        format!("Brickset API: {message}"),
                        axum::http::StatusCode::BAD_GATEWAY,
                    ));
                }
            }
            return Ok(value);
        }

        Err(last_error.unwrap_or_else(rate_limited_error))
    }
}

fn rate_limited_error() -> ServiceError {
    ServiceError::domain(
        "catalog_rate_limited",
        "All Brickset API keys have reached their API limit. Try again later.",
        axum::http::StatusCode::TOO_MANY_REQUESTS,
    )
}

fn as_i64(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|s| s.trim().parse().ok()))
}

fn as_string(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::to_string)
        .or_else(|| value.as_i64().map(|n| n.to_string()))
}

fn rrp_cents(item: &Value) -> Option<i64> {
    let lego = item.get("LEGOCom")?;
    // The app formats money in EUR; DE is Brickset's euro retail-price block.
    for region in ["DE", "FR", "NL", "ES", "IT", "BE", "AT"] {
        let Some(price) = lego.get(region).and_then(|r| r.get("retailPrice")) else {
            continue;
        };
        let euros = price
            .as_f64()
            .or_else(|| price.as_str().and_then(|s| s.trim().parse().ok()));
        if let Some(euros) = euros {
            if euros > 0.0 {
                return Some((euros * 100.0).round() as i64);
            }
        }
    }
    None
}

fn image_url(item: &Value) -> Option<String> {
    item.get("image")
        .and_then(|image| {
            image
                .get("imageURL")
                .or_else(|| image.get("thumbnailURL"))
                .or_else(|| image.as_str().map(|_| image))
        })
        .and_then(Value::as_str)
        .or_else(|| item.get("imageURL").and_then(Value::as_str))
        .map(str::to_string)
}

fn page_from_item(item: &Value, requested: &str) -> ApiResult<SetPage> {
    let name = item
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ServiceError::domain(
                "catalog_bad_response",
                "The Brickset API returned a set without a name.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        })?
        .to_string();

    let number = item
        .get("number")
        .and_then(as_string)
        .unwrap_or_else(|| requested.to_string());
    let set_number = if number.contains('-') {
        number
    } else {
        let variant = item.get("numberVariant").and_then(as_i64).unwrap_or(1);
        format!("{number}-{variant}")
    };

    Ok(SetPage {
        set_number,
        name,
        theme: item
            .get("theme")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        theme_group: item
            .get("themeGroup")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        subtheme: item
            .get("subtheme")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        year_released: item.get("year").and_then(as_i64),
        piece_count: item.get("pieces").and_then(as_i64),
        minifig_count: item.get("minifigs").and_then(as_i64),
        retail_price_cents: rrp_cents(item),
        retail_currency: "EUR".to_string(),
        value_new_cents: None,
        value_used_cents: None,
        retail_is_estimate: false,
        image_url: image_url(item),
    })
}

impl Provider for BricksetApi {
    fn id(&self) -> &'static str {
        "brickset-api"
    }

    fn label(&self) -> &'static str {
        "Brickset"
    }

    fn priority(&self) -> u8 {
        0
    }

    fn configured(&self) -> bool {
        self.pool_len() > 0
    }

    fn requires_credentials(&self) -> bool {
        true
    }

    fn supports_catalog(&self) -> bool {
        true
    }

    fn supports_prices(&self) -> bool {
        true
    }

    fn fetch_quote(&self, normalized_set_number: &str, _set_name: &str) -> ApiResult<Quote> {
        // The keyed API carries set facts and launch RRP (LEGOCom), not current
        // New/Used market values; that is still the introduction part of a
        // price quote, and it keeps the public Brickset page out of price
        // rescans.
        let page = self.fetch_set(normalized_set_number)?;
        Ok(Quote {
            intro_cents: page.retail_price_cents,
            intro_is_estimate: page.retail_is_estimate,
            ..Quote::default()
        })
    }

    fn fetch_retail_price(
        &self,
        normalized_set_number: &str,
    ) -> ApiResult<Option<crate::integrations::model::RetailPrice>> {
        let page = self.fetch_set(normalized_set_number)?;
        Ok(page
            .retail_price_cents
            .map(|cents| crate::integrations::model::RetailPrice {
                cents,
                is_estimate: page.retail_is_estimate,
            }))
    }

    fn fetch_set(&self, normalized_set_number: &str) -> ApiResult<SetPage> {
        let normalized = normalize_set_number(normalized_set_number).ok_or_else(|| {
            ServiceError::bad_request(
                "invalid_set_number",
                "A set number is letters and digits, like 10305.",
            )
        })?;
        let requested_variant = normalized
            .split_once('-')
            .and_then(|(_, v)| v.parse::<i64>().ok());

        // Brickset's API keys `setNumber` on the variant form (`10305-1`); the
        // bare number returns zero matches.
        let root = self.fetch_sets(&normalized)?;
        let sets = root
            .get("sets")
            .and_then(Value::as_array)
            .or_else(|| root.as_array())
            .ok_or_else(|| {
                ServiceError::domain(
                    "catalog_bad_response",
                    "The Brickset API returned no set list.",
                    axum::http::StatusCode::BAD_GATEWAY,
                )
            })?;

        if sets.is_empty() {
            return Err(ServiceError::not_found(
                "set_not_found",
                "That set number is not in the catalog.",
            ));
        }

        // Prefer the exact variant requested; fall back to the only/first row if
        // the API returned a different variant representation.
        let chosen = sets
            .iter()
            .find(|item| {
                let number = item.get("number").and_then(as_string).unwrap_or_default();
                let full = if number.contains('-') {
                    number
                } else {
                    let variant = item.get("numberVariant").and_then(as_i64).unwrap_or(1);
                    format!("{number}-{variant}")
                };
                full.eq_ignore_ascii_case(&normalized)
            })
            .or_else(|| {
                sets.iter().find(|item| {
                    item.get("number")
                        .and_then(as_string)
                        .is_some_and(|n| n.eq_ignore_ascii_case(&normalized))
                        && requested_variant.is_none_or(|v| {
                            item.get("numberVariant").and_then(as_i64).unwrap_or(1) == v
                        })
                })
            })
            .unwrap_or(&sets[0]);

        page_from_item(chosen, &normalized)
    }
}
