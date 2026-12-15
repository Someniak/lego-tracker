//! SPA static-file fallback.
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;

use crate::state::AppState;

/// Serve the built SPA. A request for a real file is served as-is; anything else
/// gets `index.html` so the client-side router can handle deep links.
pub(super) async fn handler(
    State(state): State<AppState>,
    uri: axum::http::Uri,
) -> impl IntoResponse {
    let dist = std::path::Path::new(&state.config.static_dir);
    let index = dist.join("index.html");

    let requested = uri.path().trim_start_matches('/');
    // `..` is not a path the SPA can have; refusing it keeps the static lookup
    // from ever escaping `dist`.
    if !requested.is_empty() && !requested.contains("..") {
        let candidate = dist.join(requested);
        if candidate.is_file() {
            if let Ok(bytes) = tokio::fs::read(&candidate).await {
                return (
                    StatusCode::OK,
                    [(axum::http::header::CONTENT_TYPE, content_type(&candidate))],
                    bytes,
                )
                    .into_response();
            }
        }
    }

    match tokio::fs::read(&index).await {
        Ok(bytes) => (
            StatusCode::OK,
            [(axum::http::header::CONTENT_TYPE, "text/html; charset=utf-8")],
            bytes,
        )
            .into_response(),
        Err(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            "The frontend has not been built yet. Run `npm run build` in frontend/.",
        )
            .into_response(),
    }
}

fn content_type(path: &std::path::Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "webmanifest" => "application/manifest+json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "map" => "application/json",
        _ => "application/octet-stream",
    }
}
