//! Effective provider settings loaded from the environment and the in-app
//! settings table. Secrets are never formatted through `Debug`.

/// Upper bound for the public Brickset pacing gap (one hour). Larger values
/// would silently park every public lookup indefinitely.
pub const MAX_BRICKSET_PUBLIC_GAP_MS: u64 = 3_600_000;
pub const DEFAULT_BRICKSET_PUBLIC_GAP_MS: u64 = 3_000;

/// Parse a public Brickset gap in milliseconds. Zero, non-numeric and
/// out-of-range values are invalid; callers choose whether to fall back or
/// reject the update.
pub fn parse_public_gap_ms(raw: &str) -> Option<u64> {
    raw.trim()
        .parse::<u64>()
        .ok()
        .filter(|ms| (1..=MAX_BRICKSET_PUBLIC_GAP_MS).contains(ms))
}

/// Provider credentials, options and optional endpoint overrides supplied to
/// the provider constructors.
#[derive(Clone)]
pub struct ProviderSettings {
    pub brickset_api_keys: Vec<String>,
    pub brickset_public_prices: bool,
    pub brickset_public_gap_ms: u64,
    pub rebrickable_api_key: String,
    pub brickowl_api_key: String,
    pub brickowl_country: Option<String>,
    pub bricklink_consumer_key: String,
    pub bricklink_consumer_secret: String,
    pub bricklink_token_value: String,
    pub bricklink_token_secret: String,
    /// Optional endpoint overrides (dev fixtures, mocks, proxies). `None` means
    /// use the provider's public default.
    pub brickset_api_base_url: Option<String>,
    pub brickset_public_base_url: Option<String>,
    pub rebrickable_api_base_url: Option<String>,
    pub brickowl_api_base_url: Option<String>,
    pub brickowl_public_base_url: Option<String>,
    pub brickowl_fx_url: Option<String>,
    pub bricklink_api_base_url: Option<String>,
    pub image_base_url: Option<String>,
}

impl std::fmt::Debug for ProviderSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderSettings")
            .field(
                "brickset_api_keys",
                &format_args!("<{} redacted>", self.brickset_api_keys.len()),
            )
            .field("brickset_public_prices", &self.brickset_public_prices)
            .field("brickset_public_gap_ms", &self.brickset_public_gap_ms)
            .field("rebrickable_api_key", &"<redacted>")
            .field("brickowl_api_key", &"<redacted>")
            .field("brickowl_country", &self.brickowl_country)
            .field("bricklink_credentials", &"<redacted>")
            .field("endpoint_overrides", &self.endpoint_overrides_present())
            .finish()
    }
}

impl ProviderSettings {
    /// Split a pasted key list on commas, semicolons or newlines, trimming
    /// blanks and removing duplicates while preserving order.
    pub fn parse_keys(raw: &str) -> Vec<String> {
        let mut keys = Vec::new();
        for part in raw.split([',', ';', '\n', '\r']) {
            let key = part.trim();
            if !key.is_empty() && !keys.iter().any(|seen| seen == key) {
                keys.push(key.to_string());
            }
        }
        keys
    }

    pub fn from_env() -> Self {
        let mut brickset_api_keys = Vec::new();
        for var in ["BRICKSET_API_KEY", "BRICKSET_API_KEYS"] {
            if let Ok(raw) = std::env::var(var) {
                for key in Self::parse_keys(&raw) {
                    if !brickset_api_keys.contains(&key) {
                        brickset_api_keys.push(key);
                    }
                }
            }
        }
        let truthy = |name: &str| {
            std::env::var(name)
                .map(|value| {
                    matches!(
                        value.trim().to_ascii_lowercase().as_str(),
                        "1" | "true" | "yes" | "on"
                    )
                })
                .unwrap_or(false)
        };
        let trimmed = |name: &str| std::env::var(name).unwrap_or_default().trim().to_string();
        let optional_url = |name: &str| {
            std::env::var(name).ok().and_then(|value| {
                let trimmed = value.trim().trim_end_matches('/').to_string();
                (!trimmed.is_empty()).then_some(trimmed)
            })
        };
        let gap_ms = std::env::var("BRICKSET_PUBLIC_GAP_MS")
            .ok()
            .and_then(|value| parse_public_gap_ms(&value))
            .unwrap_or(DEFAULT_BRICKSET_PUBLIC_GAP_MS);
        let country = std::env::var("BRICKOWL_COUNTRY")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());

        Self {
            brickset_api_keys,
            brickset_public_prices: truthy("BRICKSET_PUBLIC_PRICES"),
            brickset_public_gap_ms: gap_ms,
            rebrickable_api_key: trimmed("REBRICKABLE_API_KEY"),
            brickowl_api_key: trimmed("BRICKOWL_API_KEY"),
            brickowl_country: country,
            bricklink_consumer_key: trimmed("BRICKLINK_CONSUMER_KEY"),
            bricklink_consumer_secret: trimmed("BRICKLINK_CONSUMER_SECRET"),
            bricklink_token_value: trimmed("BRICKLINK_TOKEN_VALUE"),
            bricklink_token_secret: trimmed("BRICKLINK_TOKEN_SECRET"),
            brickset_api_base_url: optional_url("BRICKSET_API_BASE_URL"),
            brickset_public_base_url: optional_url("CATALOG_BASE_URL"),
            rebrickable_api_base_url: optional_url("REBRICKABLE_BASE_URL"),
            brickowl_api_base_url: optional_url("BRICKOWL_API_BASE_URL"),
            brickowl_public_base_url: optional_url("BRICKOWL_BASE_URL"),
            brickowl_fx_url: optional_url("BRICKOWL_FX_URL"),
            bricklink_api_base_url: optional_url("BRICKLINK_API_BASE_URL"),
            image_base_url: optional_url("IMAGE_BASE_URL"),
        }
    }

    fn endpoint_overrides_present(&self) -> usize {
        [
            &self.brickset_api_base_url,
            &self.brickset_public_base_url,
            &self.rebrickable_api_base_url,
            &self.brickowl_api_base_url,
            &self.brickowl_public_base_url,
            &self.brickowl_fx_url,
            &self.bricklink_api_base_url,
            &self.image_base_url,
        ]
        .into_iter()
        .filter(|value| value.is_some())
        .count()
    }
}
