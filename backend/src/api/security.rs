//! Baseline HTTP security headers and the same-origin guard for routes whose GET
//! can trigger outbound fetches or write permanent cache rows.
use axum::extract::{FromRequestParts, Request};
use axum::http::request::Parts;
use axum::http::{HeaderName, HeaderValue, StatusCode, Uri, header};
use axum::middleware::Next;
use axum::response::Response;

use crate::error::ServiceError;

const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; \
    script-src 'self'; \
    style-src 'self' 'unsafe-inline' https://fonts.googleapis.com; \
    font-src 'self' https://fonts.gstatic.com; \
    img-src 'self' data:; \
    connect-src 'self'; \
    object-src 'none'; \
    base-uri 'self'; \
    form-action 'self'; \
    frame-ancestors 'none'";

const REFERRER_POLICY: &str = "same-origin";
const CROSS_ORIGIN_OPENER_POLICY: &str = "same-origin";

/// Attach the baseline headers to every response: SPA documents, static assets,
/// API JSON and cached images. HSTS stays at the TLS-terminating proxy.
pub async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        HeaderName::from_static("content-security-policy"),
        HeaderValue::from_static(CONTENT_SECURITY_POLICY),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static(REFERRER_POLICY),
    );
    headers.insert(
        HeaderName::from_static("cross-origin-opener-policy"),
        HeaderValue::from_static(CROSS_ORIGIN_OPENER_POLICY),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    response
}

/// Extractor that rejects cross-site requests while keeping non-browser API
/// clients and same-origin browser requests working. Applied to the catalog
/// set/image routes because their GET requests can spend an outbound request
/// and write a permanent cache row.
pub struct SameOrigin;

impl<S> FromRequestParts<S> for SameOrigin
where
    S: Send + Sync,
{
    type Rejection = ServiceError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        check_same_origin(parts)?;
        Ok(Self)
    }
}

fn check_same_origin(parts: &Parts) -> Result<(), ServiceError> {
    let headers = &parts.headers;
    let fetch_site = headers
        .get("sec-fetch-site")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim().to_ascii_lowercase());

    if let Some(site) = fetch_site.as_deref()
        && !matches!(site, "same-origin" | "none")
    {
        return Err(cross_site_request());
    }

    let authority = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            parts
                .uri
                .authority()
                .map(|value| value.as_str().to_string())
        });

    if let Some(origin) = headers.get(header::ORIGIN) {
        let origin = origin.to_str().map_err(|_| cross_site_request())?;
        if !origin_matches(origin, authority.as_deref(), fetch_site.as_deref()) {
            return Err(cross_site_request());
        }
    }
    if let Some(referer) = headers.get(header::REFERER) {
        let referer = referer.to_str().map_err(|_| cross_site_request())?;
        if !origin_matches(referer, authority.as_deref(), fetch_site.as_deref()) {
            return Err(cross_site_request());
        }
    }
    Ok(())
}

fn origin_matches(value: &str, authority: Option<&str>, fetch_site: Option<&str>) -> bool {
    let Ok(uri) = value.parse::<Uri>() else {
        return false;
    };
    let Some(host) = uri.host() else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    let port = uri.port_u16().or_else(|| match uri.scheme_str() {
        Some("http") => Some(80),
        Some("https") => Some(443),
        _ => None,
    });
    let Some(port) = port else {
        return false;
    };
    let Some(authority) = authority else {
        // No Host header to compare against: trust only the browser's explicit
        // same-origin Fetch Metadata signal, never an unsupported Origin alone.
        return fetch_site == Some("same-origin");
    };
    let Ok(parsed) = format!("http://{authority}").parse::<Uri>() else {
        return false;
    };
    let Some(auth_host) = parsed.host() else {
        return false;
    };
    if auth_host.to_ascii_lowercase() != host {
        return false;
    }
    match parsed.port_u16() {
        Some(auth_port) => auth_port == port,
        None => port == 80 || port == 443,
    }
}

fn cross_site_request() -> ServiceError {
    ServiceError::domain(
        "cross_site_request",
        "Cross-site requests are not allowed for this action.",
        StatusCode::FORBIDDEN,
    )
}
