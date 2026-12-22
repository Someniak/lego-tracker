//! Public Brickset set-page fetcher.
use crate::error::{ApiResult, ServiceError};

use crate::integrations::http::{BROWSER_UA, transport_kind};
use crate::integrations::model::SetPage;
use crate::integrations::settings::ProviderSettings;

use super::{normalize_set_number, parse_set_page};

/// Brickset's public set page. No key, no auth, no query parameters.
const BASE_URL: &str = "https://brickset.com/sets";

/// Where set pages are read from.
///
/// A field rather than a global read at request time: `cargo test` runs tests in
/// parallel threads in one process, so a shared environment variable is a data
/// race that lets one test's fake server leak into another's client.
#[derive(Clone)]
pub struct Source {
    base_url: String,
}

impl Source {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
        }
    }

    pub fn from_settings(settings: &ProviderSettings) -> Self {
        Self::new(
            settings
                .brickset_public_base_url
                .clone()
                .unwrap_or_else(|| BASE_URL.to_string()),
        )
    }

    /// The normal path: the real site, unless `CATALOG_BASE_URL` points elsewhere
    /// (local development against a saved page).
    pub fn from_env() -> Self {
        Self::from_settings(&ProviderSettings::from_env())
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Fetch and parse one set page.
    pub fn fetch_set_page(&self, set_number: &str) -> ApiResult<SetPage> {
        let number = normalize_set_number(set_number).ok_or_else(|| {
            ServiceError::bad_request(
                "invalid_set_number",
                "A set number is letters and digits, like 10305.",
            )
        })?;

        let url = format!("{}/{number}", self.base_url);
        let body = ureq::get(&url)
            .set("User-Agent", BROWSER_UA)
            .set("Accept", "text/html,application/xhtml+xml")
            .set("Accept-Language", "en-GB,en;q=0.9")
            .timeout(std::time::Duration::from_secs(20))
            .call()
            .map_err(|err| match err {
                ureq::Error::Status(404, _) => ServiceError::not_found(
                    "set_not_found",
                    "That set number is not in the catalog.",
                ),
                // 429 is the one failure a collector can act on, and the advice
                // is "wait", not "type it in by hand".
                ureq::Error::Status(429, _) => {
                    tracing::warn!(%number, "catalog rate-limited the request");
                    ServiceError::domain(
                        "catalog_rate_limited",
                        "The catalog is rate-limiting lookups. Try again later.",
                        axum::http::StatusCode::TOO_MANY_REQUESTS,
                    )
                }
                ureq::Error::Status(code, _) => {
                    tracing::warn!(status = code, %number, "catalog page rejected the request");
                    ServiceError::domain(
                        "catalog_unavailable",
                        "The catalog could not be reached; enter the details by hand.",
                        axum::http::StatusCode::BAD_GATEWAY,
                    )
                }
                other => {
                    tracing::warn!(
                        error = %transport_kind(&other),
                        %number,
                        "catalog unreachable"
                    );
                    ServiceError::domain(
                        "catalog_unreachable",
                        "The catalog could not be reached; enter the details by hand.",
                        axum::http::StatusCode::BAD_GATEWAY,
                    )
                }
            })?
            .into_string()
            .map_err(|err| {
                tracing::warn!(error = %err, "catalog page was not readable text");
                ServiceError::domain(
                    "catalog_bad_response",
                    "The catalog returned an unreadable page.",
                    axum::http::StatusCode::BAD_GATEWAY,
                )
            })?;

        parse_set_page(&number, &body)
    }
}

/// Fetch and parse one set page, against the real site.
pub fn fetch_set_page(set_number: &str) -> ApiResult<SetPage> {
    Source::from_env().fetch_set_page(set_number)
}
