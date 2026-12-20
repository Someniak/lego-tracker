//! Shared outbound HTTP defaults for providers.
use std::time::Duration;

use crate::error::{ApiResult, ServiceError};
use crate::integrations::pacing::Pacer;

/// The `User-Agent` every outbound fetch uses.
///
/// A browser-ish UA is not deception: these sites serve 429 or a bot check to
/// the default library UA far more readily than to a browser one, and every
/// fetch here is one GET per thing, ever (the result is cached permanently).
/// One constant so the callers cannot drift apart.
pub const BROWSER_UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 \
                             (KHTML, like Gecko) Chrome/120.0 Safari/537.36";

/// Paced HTML GET used by the public page scrapers.
pub(crate) fn get_html(base_gap: &Pacer, url: &str, accept: &str) -> ApiResult<String> {
    if !base_gap.wait() {
        return Err(ServiceError::domain(
            "price_rate_limited",
            "A price source is rate-limiting lookups. Try again in a minute.",
            axum::http::StatusCode::TOO_MANY_REQUESTS,
        ));
    }
    let response = ureq::get(url)
        .set("User-Agent", BROWSER_UA)
        .set("Accept", accept)
        .set("Accept-Language", "en-GB,en;q=0.9")
        .timeout(Duration::from_secs(20))
        .call()
        .map_err(|err| map_transport(err, url))?;

    // A price source may answer 200 with an empty body when it refuses a
    // non-browser client. Parsing it as HTML would look like "no prices", so
    // the parsers report no quote instead of inventing a figure.
    response.into_string().map_err(|err| {
        tracing::warn!(error = %err, %url, "price source returned unreadable text");
        ServiceError::domain(
            "price_bad_response",
            "A price source returned an unreadable page.",
            axum::http::StatusCode::BAD_GATEWAY,
        )
    })
}

/// Map a price-source transport failure onto the stable codes the SPA uses.
pub(crate) fn map_transport(err: ureq::Error, url: &str) -> ServiceError {
    match err {
        ureq::Error::Status(404, _) => {
            ServiceError::not_found("price_not_found", "That set is not on this price source.")
        }
        // A 202 with an empty body is a source refusal, which is a transport
        // failure as far as this module is concerned.
        ureq::Error::Status(429, _) => {
            tracing::warn!(%url, "price source rate-limited the request");
            ServiceError::domain(
                "price_rate_limited",
                "A price source is rate-limiting lookups. Try again in a minute.",
                axum::http::StatusCode::TOO_MANY_REQUESTS,
            )
        }
        ureq::Error::Status(code, _) => {
            tracing::warn!(status = code, %url, "price source rejected the request");
            ServiceError::domain(
                "price_unavailable",
                "A price source could not be read.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        }
        other => {
            tracing::warn!(error = %other, %url, "price source unreachable");
            ServiceError::domain(
                "price_unreachable",
                "A price source could not be reached.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        }
    }
}
