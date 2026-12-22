//! Catalog lookup and image routes.
use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};

use crate::error::{ApiResult, ServiceError};
use crate::images;
use crate::models::KitId;
use crate::services::catalog;
use crate::session::CurrentUser;
use crate::state::AppState;

use super::security::SameOrigin;

pub(super) fn router() -> Router<AppState> {
    Router::new()
        // Lookups return data to prefill a form; refresh-existing is the one
        // catalog route that writes refreshed facts and missing RRPs onto kits.
        .route("/catalog/status", get(catalog_status))
        .route("/catalog/set/{set_number}", get(catalog_set))
        // Refreshing is a state-changing action; POST is the preferred path and
        // the legacy GET `?refresh=true` stays guarded by the same-origin check.
        .route(
            "/catalog/set/{set_number}/refresh",
            post(catalog_set_refresh),
        )
        .route("/catalog/refresh-existing", post(refresh_existing_entries))
        // Public and cacheable: an <img> cannot authenticate.
        .route("/catalog/image/{kind}/{key}", get(catalog_image))
}

async fn refresh_existing_entries(
    State(state): State<AppState>,
    user: CurrentUser,
    _same_origin: SameOrigin,
) -> ApiResult<impl IntoResponse> {
    let catalog = state.providers.catalog();
    Ok(Json(
        catalog::refresh_existing(&state.db, &catalog, user.id).await?,
    ))
}

async fn catalog_status(State(state): State<AppState>) -> ApiResult<impl IntoResponse> {
    let catalog = state.providers.catalog();
    let source = catalog.source_label();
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
    _same_origin: SameOrigin,
    Path(set_number): Path<String>,
    Query(q): Query<CatalogQuery>,
) -> ApiResult<impl IntoResponse> {
    lookup_set(state, user, set_number, q.kit_id.map(KitId::new), q.refresh).await
}

async fn catalog_set_refresh(
    State(state): State<AppState>,
    user: CurrentUser,
    _same_origin: SameOrigin,
    Path(set_number): Path<String>,
) -> ApiResult<impl IntoResponse> {
    lookup_set(state, user, set_number, None, true).await
}

async fn lookup_set(
    state: AppState,
    user: CurrentUser,
    set_number: String,
    kit_id: Option<KitId>,
    refresh: bool,
) -> ApiResult<Json<catalog::ImportedKit>> {
    // Normalise before locking: "10305" and "10305-1" are the same cache key
    // and must share one single-flight guard.
    let lock_key = catalog::lock_key(&set_number)?;
    let _guard = state.key_locks.lock(&lock_key).await;
    let catalog = state.providers.catalog();
    let imported =
        catalog::lookup(&state.db, &catalog, user.id, &set_number, kit_id, refresh).await?;
    Ok(Json(imported))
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
    _same_origin: SameOrigin,
    Path((kind, key)): Path<(String, String)>,
) -> ApiResult<axum::response::Response> {
    let (kind_label, kind) = match kind.as_str() {
        "set" => ("set", images::Kind::Set),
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
