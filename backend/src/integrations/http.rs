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

/// A log-safe URL: scheme, host and path only. Query strings, fragments and
/// userinfo may carry credentials (provider keys, basic auth), so they never
/// reach a log line.
pub(crate) fn redact_url(raw: &str) -> String {
    let without_fragment = raw.split('#').next().unwrap_or(raw);
    let without_query = without_fragment
        .split('?')
        .next()
        .unwrap_or(without_fragment);
    let Some((scheme, rest)) = without_query.split_once("://") else {
        return without_query.to_string();
    };
    let (authority, path) = match rest.split_once('/') {
        Some((authority, path)) => (authority, format!("/{path}")),
        None => (rest, String::new()),
    };
    let host = authority.rsplit('@').next().unwrap_or(authority);
    format!("{scheme}://{host}{path}")
}

/// Safe description of an outbound failure. `ureq::Error`'s `Display` embeds the
/// full request URL (and bad-header messages can echo header values), so logs
/// use only the error kind or status code instead.
pub(crate) fn transport_kind(err: &ureq::Error) -> String {
    match err {
        ureq::Error::Status(code, _) => format!("status {code}"),
        ureq::Error::Transport(transport) => transport.kind().to_string(),
    }
}

/// Paced HTML GET used by the public page scrapers.
pub(crate) fn get_html(base_gap: &Pacer, url: &str, accept: &str) -> ApiResult<String> {
    if !base_gap.wait() {
        return Err(ServiceError::domain(
            "price_rate_limited",
            "A price source is rate-limiting lookups. Try again later.",
            axum::http::StatusCode::TOO_MANY_REQUESTS,
        ));
    }
    let safe_url = redact_url(url);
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
        tracing::warn!(error = %err, %safe_url, "price source returned unreadable text");
        ServiceError::domain(
            "price_bad_response",
            "A price source returned an unreadable page.",
            axum::http::StatusCode::BAD_GATEWAY,
        )
    })
}

/// Map a price-source transport failure onto the stable codes the SPA uses.
pub(crate) fn map_transport(err: ureq::Error, url: &str) -> ServiceError {
    let safe_url = redact_url(url);
    match err {
        ureq::Error::Status(404, _) => {
            ServiceError::not_found("price_not_found", "That set is not on this price source.")
        }
        // A 202 with an empty body is a source refusal, which is a transport
        // failure as far as this module is concerned.
        ureq::Error::Status(429, _) => {
            tracing::warn!(%safe_url, "price source rate-limited the request");
            ServiceError::domain(
                "price_rate_limited",
                "A price source is rate-limiting lookups. Try again later.",
                axum::http::StatusCode::TOO_MANY_REQUESTS,
            )
        }
        ureq::Error::Status(code, _) => {
            tracing::warn!(status = code, %safe_url, "price source rejected the request");
            ServiceError::domain(
                "price_unavailable",
                "A price source could not be read.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        }
        other => {
            tracing::warn!(error = %transport_kind(&other), %safe_url, "price source unreachable");
            ServiceError::domain(
                "price_unreachable",
                "A price source could not be reached.",
                axum::http::StatusCode::BAD_GATEWAY,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::redact_url;

    #[test]
    fn redact_url_drops_credentials_query_and_fragment() {
        assert_eq!(
            redact_url("https://user:pass@example.com/api/v1?key=SECRET&x=1#frag"),
            "https://example.com/api/v1"
        );
        assert_eq!(
            redact_url("http://127.0.0.1:1/v1/catalog/id_lookup?key=OWL_SECRET"),
            "http://127.0.0.1:1/v1/catalog/id_lookup"
        );
        assert_eq!(redact_url("https://example.com"), "https://example.com");
    }
}
