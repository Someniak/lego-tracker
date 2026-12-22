//! In-app provider settings: write-only secrets, environment fallback and live
//! provider reload. Secret values never leave this module in a response or log.
use std::collections::HashMap;

use sqlx::SqlitePool;

use crate::error::{ApiResult, ServiceError};
use crate::integrations::settings::{MAX_BRICKSET_PUBLIC_GAP_MS, parse_public_gap_ms};
use crate::integrations::{self, ProviderSettings, Registry};
use crate::repositories::settings as repo;

/// Upper bounds for values accepted by the settings API. Secrets are capped so
/// a saved override cannot grow the database or an outbound header without
/// bound; the key pool is larger because it can hold several keys.
pub const MAX_SECRET_LEN: usize = 4_096;
pub const MAX_KEY_POOL_LEN: usize = 16 * 1024;
pub const MAX_SETTING_TEXT_LEN: usize = 2_048;
pub const MAX_COUNTRY_LEN: usize = 64;

const K_BRICKSET_KEYS: &str = "brickset_api_keys";
const K_BRICKSET_PUBLIC_PRICES: &str = "brickset_public_prices";
const K_BRICKSET_PUBLIC_GAP_MS: &str = "brickset_public_gap_ms";
const K_REBRICKABLE_KEY: &str = "rebrickable_api_key";
const K_BRICKOWL_KEY: &str = "brickowl_api_key";
const K_BRICKOWL_COUNTRY: &str = "brickowl_country";
const K_BRICKLINK_CONSUMER_KEY: &str = "bricklink_consumer_key";
const K_BRICKLINK_CONSUMER_SECRET: &str = "bricklink_consumer_secret";
const K_BRICKLINK_TOKEN_VALUE: &str = "bricklink_token_value";
const K_BRICKLINK_TOKEN_SECRET: &str = "bricklink_token_secret";
const K_BRICKSET_API_BASE_URL: &str = "brickset_api_base_url";
const K_BRICKSET_PUBLIC_BASE_URL: &str = "brickset_public_base_url";
const K_REBRICKABLE_API_BASE_URL: &str = "rebrickable_api_base_url";
const K_BRICKOWL_API_BASE_URL: &str = "brickowl_api_base_url";
const K_BRICKOWL_PUBLIC_BASE_URL: &str = "brickowl_public_base_url";
const K_BRICKOWL_FX_URL: &str = "brickowl_fx_url";
const K_BRICKLINK_API_BASE_URL: &str = "bricklink_api_base_url";
const K_IMAGE_BASE_URL: &str = "image_base_url";

/// Whether a secret is configured and where it came from. The value itself is
/// intentionally absent.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SecretStatus {
    pub configured: bool,
    /// `"app"`, `"environment"` or `"none"`.
    pub source: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
}

#[derive(Debug, serde::Serialize)]
pub struct SettingsOut {
    pub brickset_api_keys: SecretStatus,
    pub brickset_public_prices: bool,
    pub brickset_public_gap_ms: u64,
    pub rebrickable_api_key: SecretStatus,
    pub brickowl_api_key: SecretStatus,
    pub brickowl_country: String,
    pub bricklink_consumer_key: SecretStatus,
    pub bricklink_consumer_secret: SecretStatus,
    pub bricklink_token_value: SecretStatus,
    pub bricklink_token_secret: SecretStatus,
    /// Optional endpoint overrides; `null` means the provider default.
    pub brickset_api_base_url: Option<String>,
    pub brickset_public_base_url: Option<String>,
    pub rebrickable_api_base_url: Option<String>,
    pub brickowl_api_base_url: Option<String>,
    pub brickowl_public_base_url: Option<String>,
    pub brickowl_fx_url: Option<String>,
    pub bricklink_api_base_url: Option<String>,
    pub image_base_url: Option<String>,
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(default)]
pub struct SettingsUpdate {
    pub brickset_api_keys: Option<String>,
    pub brickset_public_prices: Option<bool>,
    pub brickset_public_gap_ms: Option<u64>,
    pub rebrickable_api_key: Option<String>,
    pub brickowl_api_key: Option<String>,
    pub brickowl_country: Option<String>,
    pub bricklink_consumer_key: Option<String>,
    pub bricklink_consumer_secret: Option<String>,
    pub bricklink_token_value: Option<String>,
    pub bricklink_token_secret: Option<String>,
    pub brickset_api_base_url: Option<String>,
    pub brickset_public_base_url: Option<String>,
    pub rebrickable_api_base_url: Option<String>,
    pub brickowl_api_base_url: Option<String>,
    pub brickowl_public_base_url: Option<String>,
    pub brickowl_fx_url: Option<String>,
    pub bricklink_api_base_url: Option<String>,
    pub image_base_url: Option<String>,
}

fn parse_bool(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

fn effective_from(stored: &HashMap<String, String>, env: &ProviderSettings) -> ProviderSettings {
    let mut settings = env.clone();
    if let Some(raw) = stored.get(K_BRICKSET_KEYS) {
        settings.brickset_api_keys = ProviderSettings::parse_keys(raw);
    }
    if let Some(raw) = stored.get(K_BRICKSET_PUBLIC_PRICES) {
        settings.brickset_public_prices = parse_bool(raw);
    }
    if let Some(raw) = stored.get(K_BRICKSET_PUBLIC_GAP_MS)
        && let Some(ms) = parse_public_gap_ms(raw)
    {
        settings.brickset_public_gap_ms = ms;
    }
    if let Some(raw) = stored.get(K_REBRICKABLE_KEY) {
        settings.rebrickable_api_key = raw.trim().to_string();
    }
    if let Some(raw) = stored.get(K_BRICKOWL_KEY) {
        settings.brickowl_api_key = raw.trim().to_string();
    }
    if let Some(raw) = stored.get(K_BRICKOWL_COUNTRY) {
        settings.brickowl_country = Some(raw.trim().to_string()).filter(|value| !value.is_empty());
    }
    if let Some(raw) = stored.get(K_BRICKLINK_CONSUMER_KEY) {
        settings.bricklink_consumer_key = raw.trim().to_string();
    }
    if let Some(raw) = stored.get(K_BRICKLINK_CONSUMER_SECRET) {
        settings.bricklink_consumer_secret = raw.trim().to_string();
    }
    if let Some(raw) = stored.get(K_BRICKLINK_TOKEN_VALUE) {
        settings.bricklink_token_value = raw.trim().to_string();
    }
    if let Some(raw) = stored.get(K_BRICKLINK_TOKEN_SECRET) {
        settings.bricklink_token_secret = raw.trim().to_string();
    }
    let endpoint = |raw: &str| {
        let trimmed = raw.trim().trim_end_matches('/');
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    };
    if let Some(raw) = stored.get(K_BRICKSET_API_BASE_URL) {
        settings.brickset_api_base_url = endpoint(raw);
    }
    if let Some(raw) = stored.get(K_BRICKSET_PUBLIC_BASE_URL) {
        settings.brickset_public_base_url = endpoint(raw);
    }
    if let Some(raw) = stored.get(K_REBRICKABLE_API_BASE_URL) {
        settings.rebrickable_api_base_url = endpoint(raw);
    }
    if let Some(raw) = stored.get(K_BRICKOWL_API_BASE_URL) {
        settings.brickowl_api_base_url = endpoint(raw);
    }
    if let Some(raw) = stored.get(K_BRICKOWL_PUBLIC_BASE_URL) {
        settings.brickowl_public_base_url = endpoint(raw);
    }
    if let Some(raw) = stored.get(K_BRICKOWL_FX_URL) {
        settings.brickowl_fx_url = endpoint(raw);
    }
    if let Some(raw) = stored.get(K_BRICKLINK_API_BASE_URL) {
        settings.bricklink_api_base_url = endpoint(raw);
    }
    if let Some(raw) = stored.get(K_IMAGE_BASE_URL) {
        settings.image_base_url = endpoint(raw);
    }
    settings
}

/// Effective provider settings for boot and after a settings update.
pub async fn provider_settings(pool: &SqlitePool) -> ApiResult<ProviderSettings> {
    let stored = repo::load_all(pool).await?;
    let env = ProviderSettings::from_env();
    Ok(effective_from(&stored, &env))
}

fn secret_status(stored: &HashMap<String, String>, app_key: &str, env_value: &str) -> SecretStatus {
    if stored
        .get(app_key)
        .is_some_and(|value| !value.trim().is_empty())
    {
        SecretStatus {
            configured: true,
            source: "app",
            count: None,
        }
    } else if !env_value.trim().is_empty() {
        SecretStatus {
            configured: true,
            source: "environment",
            count: None,
        }
    } else {
        SecretStatus {
            configured: false,
            source: "none",
            count: None,
        }
    }
}

fn view(
    stored: &HashMap<String, String>,
    env: &ProviderSettings,
    effective: &ProviderSettings,
) -> SettingsOut {
    let brickset_app = stored
        .get(K_BRICKSET_KEYS)
        .is_some_and(|raw| !ProviderSettings::parse_keys(raw).is_empty());
    let brickset_status = SecretStatus {
        configured: !effective.brickset_api_keys.is_empty(),
        source: if brickset_app {
            "app"
        } else if !env.brickset_api_keys.is_empty() {
            "environment"
        } else {
            "none"
        },
        count: Some(effective.brickset_api_keys.len()),
    };

    SettingsOut {
        brickset_api_keys: brickset_status,
        brickset_public_prices: effective.brickset_public_prices,
        brickset_public_gap_ms: effective.brickset_public_gap_ms,
        rebrickable_api_key: secret_status(stored, K_REBRICKABLE_KEY, &env.rebrickable_api_key),
        brickowl_api_key: secret_status(stored, K_BRICKOWL_KEY, &env.brickowl_api_key),
        brickowl_country: effective.brickowl_country.clone().unwrap_or_default(),
        bricklink_consumer_key: secret_status(
            stored,
            K_BRICKLINK_CONSUMER_KEY,
            &env.bricklink_consumer_key,
        ),
        bricklink_consumer_secret: secret_status(
            stored,
            K_BRICKLINK_CONSUMER_SECRET,
            &env.bricklink_consumer_secret,
        ),
        bricklink_token_value: secret_status(
            stored,
            K_BRICKLINK_TOKEN_VALUE,
            &env.bricklink_token_value,
        ),
        bricklink_token_secret: secret_status(
            stored,
            K_BRICKLINK_TOKEN_SECRET,
            &env.bricklink_token_secret,
        ),
        brickset_api_base_url: effective.brickset_api_base_url.clone(),
        brickset_public_base_url: effective.brickset_public_base_url.clone(),
        rebrickable_api_base_url: effective.rebrickable_api_base_url.clone(),
        brickowl_api_base_url: effective.brickowl_api_base_url.clone(),
        brickowl_public_base_url: effective.brickowl_public_base_url.clone(),
        brickowl_fx_url: effective.brickowl_fx_url.clone(),
        bricklink_api_base_url: effective.bricklink_api_base_url.clone(),
        image_base_url: effective.image_base_url.clone(),
    }
}

pub async fn get(pool: &SqlitePool) -> ApiResult<SettingsOut> {
    let stored = repo::load_all(pool).await?;
    let env = ProviderSettings::from_env();
    let effective = effective_from(&stored, &env);
    Ok(view(&stored, &env, &effective))
}

async fn set_secret(pool: &SqlitePool, key: &str, value: &str, now: &str) -> ApiResult<()> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        repo::delete(pool, key).await
    } else {
        repo::set(pool, key, trimmed, now).await
    }
}

async fn set_url(pool: &SqlitePool, key: &str, value: &str, now: &str) -> ApiResult<()> {
    let trimmed = value.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        repo::delete(pool, key).await
    } else {
        repo::set(pool, key, trimmed, now).await
    }
}

fn invalid_setting(message: impl Into<String>) -> ServiceError {
    ServiceError::bad_request("invalid_setting", message)
}

/// Reject oversized text and control characters. The Brickset key pool allows
/// newline and carriage-return separators because pasted key lists are split on
/// commas, semicolons or newlines by `ProviderSettings::parse_keys`.
fn validate_setting_text(
    label: &str,
    value: &str,
    max_len: usize,
    allow_key_separators: bool,
) -> ApiResult<()> {
    if value.len() > max_len {
        return Err(invalid_setting(format!(
            "{label} must be at most {max_len} characters."
        )));
    }
    let forbidden_control = value.chars().any(|ch| {
        if allow_key_separators && matches!(ch, '\n' | '\r') {
            false
        } else {
            ch.is_control()
        }
    });
    if forbidden_control {
        return Err(invalid_setting(format!(
            "{label} cannot contain control characters."
        )));
    }
    Ok(())
}

/// Validate every field before writing anything so a bad request cannot leave
/// a half-applied settings update behind.
fn validate_update(input: &SettingsUpdate) -> ApiResult<()> {
    if let Some(gap) = input.brickset_public_gap_ms
        && !(1..=MAX_BRICKSET_PUBLIC_GAP_MS).contains(&gap)
    {
        return Err(invalid_setting(format!(
            "The public Brickset gap must be between 1 and {MAX_BRICKSET_PUBLIC_GAP_MS} ms."
        )));
    }
    if let Some(raw) = input.brickset_api_keys.as_deref() {
        validate_setting_text("The Brickset API key pool", raw, MAX_KEY_POOL_LEN, true)?;
        if ProviderSettings::parse_keys(raw)
            .iter()
            .any(|key| key.len() > MAX_SECRET_LEN)
        {
            return Err(invalid_setting(format!(
                "Each Brickset API key must be at most {MAX_SECRET_LEN} characters."
            )));
        }
    }
    for (label, value) in [
        (
            "The Rebrickable API key",
            input.rebrickable_api_key.as_deref(),
        ),
        ("The BrickOwl API key", input.brickowl_api_key.as_deref()),
        (
            "The BrickLink consumer key",
            input.bricklink_consumer_key.as_deref(),
        ),
        (
            "The BrickLink consumer secret",
            input.bricklink_consumer_secret.as_deref(),
        ),
        (
            "The BrickLink token value",
            input.bricklink_token_value.as_deref(),
        ),
        (
            "The BrickLink token secret",
            input.bricklink_token_secret.as_deref(),
        ),
    ] {
        if let Some(value) = value {
            validate_setting_text(label, value, MAX_SECRET_LEN, false)?;
        }
    }
    if let Some(value) = input.brickowl_country.as_deref() {
        validate_setting_text("The BrickOwl country", value, MAX_COUNTRY_LEN, false)?;
    }
    for (label, value) in [
        (
            "The Brickset API base URL",
            input.brickset_api_base_url.as_deref(),
        ),
        (
            "The Brickset public base URL",
            input.brickset_public_base_url.as_deref(),
        ),
        (
            "The Rebrickable API base URL",
            input.rebrickable_api_base_url.as_deref(),
        ),
        (
            "The BrickOwl API base URL",
            input.brickowl_api_base_url.as_deref(),
        ),
        (
            "The BrickOwl public base URL",
            input.brickowl_public_base_url.as_deref(),
        ),
        ("The BrickOwl FX URL", input.brickowl_fx_url.as_deref()),
        (
            "The BrickLink API base URL",
            input.bricklink_api_base_url.as_deref(),
        ),
        ("The image base URL", input.image_base_url.as_deref()),
    ] {
        if let Some(value) = value {
            validate_setting_text(label, value, MAX_SETTING_TEXT_LEN, false)?;
        }
    }
    Ok(())
}

/// Persist safe updates, rebuild the provider registry from the effective
/// settings and answer the same write-only view. Absent fields stay unchanged.
pub async fn update(
    pool: &SqlitePool,
    providers: &Registry,
    images: &crate::images::Sources,
    input: SettingsUpdate,
) -> ApiResult<SettingsOut> {
    validate_update(&input)?;

    let now = chrono::Utc::now().to_rfc3339();

    if let Some(raw) = input.brickset_api_keys {
        let keys = ProviderSettings::parse_keys(&raw);
        if keys.is_empty() {
            repo::delete(pool, K_BRICKSET_KEYS).await?;
        } else {
            repo::set(pool, K_BRICKSET_KEYS, &keys.join(","), &now).await?;
        }
    }
    if let Some(enabled) = input.brickset_public_prices {
        repo::set(
            pool,
            K_BRICKSET_PUBLIC_PRICES,
            if enabled { "true" } else { "false" },
            &now,
        )
        .await?;
    }
    if let Some(gap) = input.brickset_public_gap_ms {
        repo::set(pool, K_BRICKSET_PUBLIC_GAP_MS, &gap.to_string(), &now).await?;
    }
    if let Some(value) = input.rebrickable_api_key {
        set_secret(pool, K_REBRICKABLE_KEY, &value, &now).await?;
    }
    if let Some(value) = input.brickowl_api_key {
        set_secret(pool, K_BRICKOWL_KEY, &value, &now).await?;
    }
    if let Some(value) = input.brickowl_country {
        repo::set(pool, K_BRICKOWL_COUNTRY, value.trim(), &now).await?;
    }
    if let Some(value) = input.bricklink_consumer_key {
        set_secret(pool, K_BRICKLINK_CONSUMER_KEY, &value, &now).await?;
    }
    if let Some(value) = input.bricklink_consumer_secret {
        set_secret(pool, K_BRICKLINK_CONSUMER_SECRET, &value, &now).await?;
    }
    if let Some(value) = input.bricklink_token_value {
        set_secret(pool, K_BRICKLINK_TOKEN_VALUE, &value, &now).await?;
    }
    if let Some(value) = input.bricklink_token_secret {
        set_secret(pool, K_BRICKLINK_TOKEN_SECRET, &value, &now).await?;
    }
    if let Some(value) = input.brickset_api_base_url {
        set_url(pool, K_BRICKSET_API_BASE_URL, &value, &now).await?;
    }
    if let Some(value) = input.brickset_public_base_url {
        set_url(pool, K_BRICKSET_PUBLIC_BASE_URL, &value, &now).await?;
    }
    if let Some(value) = input.rebrickable_api_base_url {
        set_url(pool, K_REBRICKABLE_API_BASE_URL, &value, &now).await?;
    }
    if let Some(value) = input.brickowl_api_base_url {
        set_url(pool, K_BRICKOWL_API_BASE_URL, &value, &now).await?;
    }
    if let Some(value) = input.brickowl_public_base_url {
        set_url(pool, K_BRICKOWL_PUBLIC_BASE_URL, &value, &now).await?;
    }
    if let Some(value) = input.brickowl_fx_url {
        set_url(pool, K_BRICKOWL_FX_URL, &value, &now).await?;
    }
    if let Some(value) = input.bricklink_api_base_url {
        set_url(pool, K_BRICKLINK_API_BASE_URL, &value, &now).await?;
    }
    if let Some(value) = input.image_base_url {
        set_url(pool, K_IMAGE_BASE_URL, &value, &now).await?;
    }

    let effective = provider_settings(pool).await?;
    providers.replace(integrations::discover_providers_with(&effective));
    images.set_base_url(effective.image_base_url.as_deref());
    get(pool).await
}
