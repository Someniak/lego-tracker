//! BrickOwl's keyed API: catalogue IDs and current EUR lot prices.
//!
//! BrickOwl authenticates GET requests with a `key` query parameter on
//! `https://api.brickowl.com/v1`. The public page remains the keyless fallback
//! when `BRICKOWL_API_KEY` is not set; this provider is only configured with a
//! key and is asked for prices in place of the public page.
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value;

const QUERY_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

use crate::error::{ApiResult, ServiceError};
use crate::integrations::brickowl::public::bare_set_number;
use crate::integrations::http::{BROWSER_UA, redact_url, transport_kind};
use crate::integrations::model::{Quote, normalize_set_number};
use crate::integrations::pacing::Pacer;
use crate::integrations::settings::ProviderSettings;
use crate::integrations::traits::Provider;

pub const PROVIDER_ID: &str = "brickowl-api";
pub const PROVIDER_LABEL: &str = "BrickOwl";

const DEFAULT_BASE_URL: &str = "https://api.brickowl.com/v1";
const AVAILABILITY_LIMIT: &str = "300";
const DEFAULT_FX_URL: &str =
    "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml";
const FX_CACHE_TTL: Duration = Duration::from_secs(6 * 60 * 60);
const FX_RETRY_DELAY: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Copy)]
struct FxRate {
    /// GBP per 1 EUR, stored as an integer decimal: `scaled / scale`.
    scaled: i128,
    scale: i128,
}

struct CachedFx {
    rate: FxRate,
    fetched: Instant,
}

#[derive(Default)]
struct FxState {
    cached: Option<CachedFx>,
    last_attempt: Option<Instant>,
}

#[derive(Clone)]
pub struct BrickOwlApi {
    api_key: String,
    base_url: String,
    fx_url: String,
    country: Option<String>,
    pacer: Pacer,
    fx: Arc<Mutex<FxState>>,
}

impl BrickOwlApi {
    pub fn from_env() -> Self {
        Self::from_settings(&ProviderSettings::from_env())
    }

    pub fn from_settings(settings: &ProviderSettings) -> Self {
        Self::new(
            settings.brickowl_api_key.clone(),
            settings
                .brickowl_api_base_url
                .clone()
                .unwrap_or_else(|| DEFAULT_BASE_URL.to_string()),
        )
        .with_country(settings.brickowl_country.clone())
        .with_fx_url(
            settings
                .brickowl_fx_url
                .clone()
                .unwrap_or_else(|| DEFAULT_FX_URL.to_string()),
        )
    }

    pub fn new(api_key: impl Into<String>, base_url: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into().trim().to_string(),
            base_url: base_url.into().trim_end_matches('/').to_string(),
            fx_url: DEFAULT_FX_URL.to_string(),
            country: None,
            pacer: Pacer::new(100),
            fx: Arc::new(Mutex::new(FxState::default())),
        }
    }

    pub fn with_gap(mut self, gap_ms: u64) -> Self {
        self.pacer = Pacer::new(gap_ms);
        self
    }

    pub fn with_country(mut self, country: Option<String>) -> Self {
        self.country = country;
        self
    }

    pub fn with_fx_url(mut self, url: impl Into<String>) -> Self {
        self.fx_url = url.into().trim().to_string();
        self
    }

    fn has_key(&self) -> bool {
        !self.api_key.is_empty()
    }

    fn get_json(&self, endpoint: &str, params: &[(&str, &str)]) -> ApiResult<Option<Value>> {
        if !self.has_key() {
            return Err(ServiceError::domain(
                "price_unavailable",
                "The BrickOwl API key is not configured.",
                axum::http::StatusCode::BAD_GATEWAY,
            ));
        }
        self.pacer.wait();
        let encode = |value: &str| utf8_percent_encode(value, QUERY_ENCODE_SET).to_string();
        let mut url = format!(
            "{}/{}?key={}",
            self.base_url,
            endpoint,
            encode(&self.api_key)
        );
        for (key, value) in params {
            url.push('&');
            url.push_str(&encode(key));
            url.push('=');
            url.push_str(&encode(value));
        }

        let response = ureq::get(&url)
            .set("Accept", "application/json")
            .set("User-Agent", BROWSER_UA)
            .timeout(Duration::from_secs(20))
            .call();

        let response = match response {
            Ok(res) => res,
            // A missing catalogue entry is an answer, not a transport failure.
            Err(ureq::Error::Status(404, _)) => return Ok(None),
            Err(ureq::Error::Status(401 | 403, _)) => {
                tracing::warn!("BrickOwl rejected the API key or denied catalog access");
                return Err(ServiceError::domain(
                    "price_unavailable",
                    "BrickOwl rejected the API key or denied catalog access; check BRICKOWL_API_KEY.",
                    axum::http::StatusCode::BAD_GATEWAY,
                ));
            }
            Err(ureq::Error::Status(429, _)) => {
                tracing::warn!("BrickOwl rate-limited the request");
                return Err(ServiceError::domain(
                    "price_rate_limited",
                    "BrickOwl is rate-limiting lookups. Try again shortly.",
                    axum::http::StatusCode::TOO_MANY_REQUESTS,
                ));
            }
            Err(ureq::Error::Status(code, _)) => {
                tracing::warn!(status = code, "BrickOwl answered with an error");
                return Err(ServiceError::domain(
                    "price_unavailable",
                    "BrickOwl could not be read.",
                    axum::http::StatusCode::BAD_GATEWAY,
                ));
            }
            Err(err) => {
                tracing::warn!(
                    error = %transport_kind(&err),
                    url = %redact_url(&url),
                    "BrickOwl API unreachable"
                );
                return Err(ServiceError::domain(
                    "price_unreachable",
                    "BrickOwl could not be reached.",
                    axum::http::StatusCode::BAD_GATEWAY,
                ));
            }
        };

        let body = response.into_string().map_err(|err| {
            tracing::warn!(error = %err, "BrickOwl API returned unreadable text");
            ServiceError::domain(
                "price_bad_response",
                "BrickOwl returned an unreadable response.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        })?;
        let value: Value = serde_json::from_str(&body).map_err(|err| {
            tracing::warn!(error = %err, "BrickOwl API returned invalid JSON");
            ServiceError::domain(
                "price_bad_response",
                "BrickOwl returned an unreadable response.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        })?;
        let api_error = value
            .get("error")
            .and_then(Value::as_str)
            .or_else(|| {
                (value.get("status").and_then(Value::as_str) == Some("error"))
                    .then(|| value.get("message").and_then(Value::as_str))
                    .flatten()
            });
        if let Some(error) = api_error {
            let lower = error.to_ascii_lowercase();
            if lower.contains("rate") || lower.contains("quota") || lower.contains("too many") {
                return Err(ServiceError::domain(
                    "price_rate_limited",
                    "BrickOwl is rate-limiting lookups. Try again shortly.",
                    axum::http::StatusCode::TOO_MANY_REQUESTS,
                ));
            }
            tracing::warn!(error, "BrickOwl API reported an error");
            if lower.contains("invalid key")
                || lower.contains("access denied")
                || lower.contains("permission")
                || lower.contains("catalog access")
            {
                return Err(ServiceError::domain(
                    "price_unavailable",
                    "BrickOwl rejected the API key or denied catalog access; check BRICKOWL_API_KEY.",
                    axum::http::StatusCode::BAD_GATEWAY,
                ));
            }
            return Err(ServiceError::domain(
                "price_unavailable",
                "BrickOwl rejected the lookup.",
                axum::http::StatusCode::BAD_GATEWAY,
            ));
        }
        Ok(Some(value))
    }

    /// BrickOwl's `set_number` lookup takes the catalog's variant form
    /// (`10305-1`); if that misses, retry the bare number (`10305`) so both
    /// stored forms resolve.
    fn lookup_boid(&self, normalized: &str) -> ApiResult<Option<String>> {
        let bare = bare_set_number(normalized);
        let mut candidates = vec![normalized];
        if bare != normalized {
            candidates.push(bare);
        }
        for id in candidates {
            let Some(value) = self.get_json(
                "catalog/id_lookup",
                &[("id", id), ("type", "Set"), ("id_type", "set_number")],
            )?
            else {
                continue;
            };
            if let Some(boid) = first_boid(&value) {
                return Ok(Some(boid));
            }
        }
        Ok(None)
    }

    fn fetch_availability(&self, boid: &str) -> ApiResult<Option<Value>> {
        let mut params = vec![("boid", boid), ("limit", AVAILABILITY_LIMIT)];
        if let Some(country) = self.country.as_deref() {
            params.push(("country", country));
        }
        self.get_json("catalog/availability", &params)
    }

    /// BrickOwl's price-history endpoint always reports GBP (it takes no
    /// currency/country conversion argument), so convert with the ECB daily
    /// reference rate before using its averages as EUR.
    fn gbp_eur_rate(&self) -> Option<FxRate> {
        {
            let state = self
                .fx
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(cached) = &state.cached
                && cached.fetched.elapsed() < FX_CACHE_TTL {
                    return Some(cached.rate);
                }
            if state
                .last_attempt
                .is_some_and(|attempt| attempt.elapsed() < FX_RETRY_DELAY)
            {
                return None;
            }
        }

        {
            let mut state = self
                .fx
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.last_attempt = Some(Instant::now());
        }

        let response = ureq::get(&self.fx_url)
            .set("Accept", "application/xml,text/xml")
            .set("User-Agent", BROWSER_UA)
            .timeout(Duration::from_secs(20))
            .call();
        let rate = match response {
            Ok(response) => response
                .into_string()
                .ok()
                .and_then(|xml| parse_ecb_gbp_rate(&xml)),
            Err(err) => {
                tracing::warn!(
                    error = %transport_kind(&err),
                    url = %redact_url(&self.fx_url),
                    "could not fetch GBP/EUR exchange rate"
                );
                None
            }
        };
        if let Some(rate) = rate {
            let mut state = self
                .fx
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.cached = Some(CachedFx {
                rate,
                fetched: Instant::now(),
            });
            Some(rate)
        } else {
            tracing::debug!(
                url = %redact_url(&self.fx_url),
                "GBP/EUR exchange rate unavailable"
            );
            None
        }
    }

    fn price_history_eur(&self, boid: &str) -> ApiResult<(Option<i64>, Option<i64>)> {
        let Some(value) = self.get_json("catalog/price_history", &[("boid", boid)])? else {
            return Ok((None, None));
        };
        let data = value.get("data").unwrap_or(&value);
        let new_gbp = data
            .get("current_average_new")
            .and_then(parse_price_cents);
        let used_gbp = data
            .get("current_average_used")
            .and_then(parse_price_cents);
        if new_gbp.is_none() && used_gbp.is_none() {
            return Ok((None, None));
        }
        let Some(rate) = self.gbp_eur_rate() else {
            return Ok((None, None));
        };
        Ok((
            new_gbp.and_then(|cents| convert_gbp_cents(cents, rate)),
            used_gbp.and_then(|cents| convert_gbp_cents(cents, rate)),
        ))
    }
}

impl Provider for BrickOwlApi {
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
        let boid = self.lookup_boid(&normalized)?.ok_or_else(|| {
            ServiceError::not_found("price_not_found", "That set is not on BrickOwl.")
        })?;
        let Some(availability) = self.fetch_availability(&boid)? else {
            return Err(ServiceError::not_found(
                "price_not_found",
                "That set is not on BrickOwl.",
            ));
        };
        let mut quote = parse_availability(&availability, PROVIDER_ID, PROVIDER_LABEL);
        if (quote.sealed_cents.is_none() || quote.opened_cents.is_none())
            && let Ok((new_cents, used_cents)) = self.price_history_eur(&boid) {
                let sealed = if quote.sealed_cents.is_none() {
                    new_cents
                } else {
                    None
                };
                let opened = if quote.opened_cents.is_none() {
                    used_cents
                } else {
                    None
                };
                if sealed.is_some() || opened.is_some() {
                    quote.add(PROVIDER_ID, PROVIDER_LABEL, sealed, opened);
                }
            }
        Ok(quote)
    }
}

/// First BrickOwl item ID from `catalog/id_lookup`, accepting either the bare
/// `{"boids": [...]}` shape or the `{"data": {"boids": [...]}}` envelope.
fn first_boid(value: &Value) -> Option<String> {
    let data = value.get("data").unwrap_or(value);
    let boids = data
        .get("boids")
        .and_then(Value::as_array)
        .or_else(|| data.as_array())?;
    for entry in boids {
        let found = match entry {
            Value::String(text) if !text.trim().is_empty() => Some(text.trim().to_string()),
            Value::Number(number) => Some(number.to_string()),
            Value::Object(object) => object
                .get("boid")
                .or_else(|| object.get("id"))
                .or_else(|| object.get("BOID"))
                .and_then(|id| match id {
                    Value::String(text) if !text.trim().is_empty() => {
                        Some(text.trim().to_string())
                    }
                    Value::Number(number) => Some(number.to_string()),
                    _ => None,
                }),
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Parse BrickOwl's `catalog/availability` lots into the cheapest EUR sealed
/// and opened figures.
///
/// BrickOwl does not convert currencies, so lots priced in another base
/// currency are ignored rather than mixed into a EUR quote. BrickOwl's coarse
/// `con` is just `new`/`used`; the set condition is in `lot_condition`
/// (`news`, `newc`, ...). Older/fixture payloads may use `full_con`/
/// `condition`, so those are checked too. Only open, positive-quantity lots
/// count.
pub fn parse_availability(value: &Value, source_id: &str, label: &str) -> Quote {
    let data = value.get("data").unwrap_or(value);
    let mut sealed: Option<i64> = None;
    let mut opened: Option<i64> = None;
    let mut lots = 0i64;

    let mut inspect = |lot: &Value| {
        if !lot_is_open(lot) {
            return;
        }
        if let Some(currency) = lot
            .get("base_currency")
            .or_else(|| lot.get("currency"))
            .and_then(Value::as_str)
            && !currency.trim().eq_ignore_ascii_case("EUR") {
                return;
            }
        let Some(cents) = lot
            .get("price")
            .or_else(|| lot.get("final_price"))
            .or_else(|| lot.get("base_price"))
            .and_then(parse_price_cents)
        else {
            return;
        };
        if cents <= 0 {
            return;
        }
        lots += 1;
        match condition_kind(lot) {
            Some(ConditionKind::Sealed) => {
                sealed = Some(sealed.map_or(cents, |current| current.min(cents)));
            }
            Some(ConditionKind::Opened) => {
                opened = Some(opened.map_or(cents, |current| current.min(cents)));
            }
            None => {}
        }
    };

    if let Some(array) = data.as_array() {
        for lot in array {
            inspect(lot);
        }
    } else if let Some(object) = data.as_object() {
        for lot in object.values() {
            inspect(lot);
        }
    }

    let mut quote = Quote {
        listings: Some(lots),
        ..Quote::default()
    };
    quote.add(source_id, label, sealed, opened);
    quote
}

#[derive(Clone, Copy)]
enum ConditionKind {
    Sealed,
    Opened,
}

fn condition_kind(lot: &Value) -> Option<ConditionKind> {
    for key in ["lot_condition", "full_con", "con", "condition"] {
        let Some(raw) = lot.get(key).and_then(Value::as_str) else {
            continue;
        };
        if let Some(kind) = classify_condition(raw) {
            return Some(kind);
        }
    }
    None
}

fn classify_condition(raw: &str) -> Option<ConditionKind> {
    let lower = raw.trim().to_ascii_lowercase();
    let compact: String = lower.chars().filter(|ch| ch.is_ascii_alphanumeric()).collect();
    if compact.is_empty()
        || compact.contains("used")
        || compact.contains("incomplete")
        || compact.contains("damaged")
    {
        return None;
    }
    if compact == "news"
        || compact == "newsealed"
        || compact == "ns"
        || (compact.contains("new") && compact.contains("sealed"))
    {
        return Some(ConditionKind::Sealed);
    }
    if compact == "newc"
        || compact == "newcomplete"
        || compact == "nc"
        || (compact.contains("new") && compact.contains("complete"))
    {
        return Some(ConditionKind::Opened);
    }
    None
}

fn lot_is_open(lot: &Value) -> bool {
    if let Some(open) = lot.get("open") {
        match open {
            Value::Bool(false) => return false,
            Value::Number(number) if number.as_i64() == Some(0) => return false,
            Value::String(text)
                if text.trim() == "0" || text.trim().eq_ignore_ascii_case("false") =>
            {
                return false;
            }
            _ => {}
        }
    }
    if let Some(quantity) = lot.get("qty").or_else(|| lot.get("quantity")) {
        let amount = match quantity {
            Value::Number(number) => number.as_i64().unwrap_or(0),
            Value::String(text) => text.trim().parse::<i64>().unwrap_or(0),
            _ => 0,
        };
        if amount <= 0 {
            return false;
        }
    }
    true
}

fn parse_price_cents(value: &Value) -> Option<i64> {
    match value {
        Value::String(text) => parse_amount_cents(text),
        Value::Number(number) => parse_amount_cents(&number.to_string()),
        _ => None,
    }
}

/// Parse a decimal amount into integer cents without a float intermediate.
/// BrickOwl prices can carry three decimal places, so the third digit rounds
/// half-up to the nearest cent.
fn parse_amount_cents(raw: &str) -> Option<i64> {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|ch| {
            ch.is_ascii_digit()
                || *ch == '.'
                || *ch == ','
                || *ch == '-'
                || ch.is_whitespace()
                || *ch == '\u{a0}'
                || *ch == '€'
                || *ch == '£'
                || *ch == '$'
        })
        .collect();
    let cleaned = cleaned
        .chars()
        .filter(|ch| !ch.is_whitespace() && *ch != '\u{a0}' && !matches!(ch, '€' | '£' | '$'))
        .collect::<String>();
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
        0 => 0i64,
        1 => frac_digits.parse::<i64>().ok()? * 10,
        2 => frac_digits.parse::<i64>().ok()?,
        _ => {
            let first_two: i64 = frac_digits[..2].parse().ok()?;
            let third: u8 = frac_digits.as_bytes()[2] - b'0';
            first_two + i64::from(third >= 5)
        }
    };
    whole.checked_mul(100)?.checked_add(frac_cents)
}

/// Pick the GBP rate out of the ECB daily reference XML (`1 EUR = rate GBP`).
fn parse_ecb_gbp_rate(xml: &str) -> Option<FxRate> {
    for quote in ['\'', '"'] {
        let needle = format!("currency={quote}GBP{quote}");
        let Some(at) = xml.find(&needle) else {
            continue;
        };
        let rest = &xml[at + needle.len()..];
        let Some(rate_at) = rest.find("rate=") else {
            continue;
        };
        let after = &rest[rate_at + "rate=".len()..];
        let first = after.chars().next()?;
        let raw = if first == '\'' || first == '"' {
            let end = after[1..].find(first)?;
            &after[1..1 + end]
        } else {
            after.split_whitespace().next()?
        };
        if let Some(rate) = parse_decimal_rate(raw) {
            return Some(rate);
        }
    }
    None
}

fn parse_decimal_rate(raw: &str) -> Option<FxRate> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return None;
    }
    let mut digits = String::new();
    let mut scale: i128 = 1;
    let mut seen_dot = false;
    for ch in trimmed.chars() {
        match ch {
            ch if ch.is_ascii_digit() => {
                digits.push(ch);
                if seen_dot {
                    scale = scale.checked_mul(10)?;
                }
            }
            '.' if !seen_dot => seen_dot = true,
            _ => return None,
        }
    }
    if digits.is_empty() {
        return None;
    }
    let scaled: i128 = digits.parse().ok()?;
    if scaled <= 0 {
        return None;
    }
    Some(FxRate { scaled, scale })
}

fn convert_gbp_cents(gbp_cents: i64, rate: FxRate) -> Option<i64> {
    if gbp_cents <= 0 {
        return None;
    }
    let numerator = i128::from(gbp_cents).checked_mul(rate.scale)?;
    let rounded = (numerator + rate.scaled / 2) / rate.scaled;
    i64::try_from(rounded).ok().filter(|cents| *cents > 0)
}
