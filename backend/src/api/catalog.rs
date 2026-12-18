//! Catalog lookup and image routes.
use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};

use crate::error::{ApiResult, ServiceError};
use crate::images;
use crate::models::KitId;
use crate::services::{catalog, partcatalog};
use crate::session::CurrentUser;
use crate::state::AppState;

pub(super) fn router() -> Router<AppState> {
    Router::new()
        // Read-only against the collection: these return data to prefill a form
        // and never write to your kits.
        .route("/catalog/status", get(catalog_status))
        .route("/catalog/set/{set_number}", get(catalog_set))
        // Part names are cached permanently in the database.
        .route("/catalog/part/{part_number}", get(catalog_part))
        // Public and cacheable: an <img> cannot authenticate.
        .route("/catalog/image/{kind}/{key}", get(catalog_image))
}

async fn catalog_status(State(state): State<AppState>) -> ApiResult<impl IntoResponse> {
    let source = state.providers.catalog().source_label();
    Ok(Json(catalog::status_from(&state.db, source).await?))
}

#[derive(serde::Deserialize)]
struct CatalogQuery {
    /// Set the kit being edited, so its own retail price and notes survive.
    kit_id: Option<i64>,
    /// Bypass the cache and read the catalog again.
    #[serde(default)]
    refresh: bool,
}

async fn catalog_set(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(set_number): Path<String>,
    Query(q): Query<CatalogQuery>,
) -> ApiResult<impl IntoResponse> {
    // Normalise before locking: "10305" and "10305-1" are the same cache key
    // and must share one single-flight guard.
    let lock_key = catalog::lock_key(&set_number)?;
    let _guard = state.key_locks.lock(&lock_key).await;
    let imported = catalog::lookup(
        &state.db,
        state.providers.catalog(),
        user.id,
        &set_number,
        q.kit_id.map(KitId::new),
        q.refresh,
    )
    .await?;
    Ok(Json(imported))
}

async fn catalog_part(
    State(state): State<AppState>,
    _user: CurrentUser,
    Path(part_number): Path<String>,
) -> ApiResult<impl IntoResponse> {
    // The cache key is case-preserving, so the lock key must be too, after
    // trimming and validation.
    let lock_key = partcatalog::lock_key(&part_number)?;
    let _guard = state.key_locks.lock(&lock_key).await;
    let found =
        partcatalog::lookup_with_providers(&state.db, state.providers.parts(), &part_number)
            .await?;
    Ok(Json(found))
}

/// Serve a cached image.
///
/// Authentication tradeoff: catalog pictures are not private, and an `<img>`
/// request can carry the same-origin session cookie (SameSite=Lax is still
/// sent for same-site subresources). Requiring `CurrentUser` keeps anonymous
/// callers from using this route to trigger outbound CDN fetches or grow the
/// permanent `images` table with arbitrary valid keys. If the session has
/// expired the browser gets the normal 401 envelope and a broken image, with
/// no data exposed.
async fn catalog_image(
    State(state): State<AppState>,
    _user: CurrentUser,
    Path((kind, key)): Path<(String, String)>,
) -> ApiResult<axum::response::Response> {
    let (kind_label, kind) = match kind.as_str() {
        "set" => ("set", images::Kind::Set),
        "part" => ("part", images::Kind::Part),
        _ => return Err(ServiceError::not_found("not_found", "Not found.")),
    };
    let Some(canonical) = state.images.canonical_key(kind, &key) else {
        return Err(ServiceError::bad_request(
            "invalid_image_key",
            "That image key is not valid.",
        ));
    };
    // Canonical keys collapse aliases of the same picture onto one lock so
    // concurrent spellings cannot both miss the cache and fetch upstream.
    let lock_key = format!("image:{kind_label}:{canonical}");
    let _guard = state.key_locks.lock(&lock_key).await;

    match images::get(&state.db, &state.images, kind, &canonical).await? {
        Some(image) => {
            let mut response = (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, image.content_type),
                    (
                        header::CACHE_CONTROL,
                        "public, max-age=31536000, immutable".to_string(),
                    ),
                ],
                image.bytes,
            )
                .into_response();
            response.headers_mut().insert(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
            Ok(response)
        }
        None => {
            // A known miss is cached permanently in SQLite; tell the browser
            // not to re-request it on every page load either.
            let mut response = StatusCode::NOT_FOUND.into_response();
            response.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, max-age=86400"),
            );
            response.headers_mut().insert(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
            Ok(response)
        }
    }
}
