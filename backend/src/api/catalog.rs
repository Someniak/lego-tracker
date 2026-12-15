//! Catalog lookup and image routes.
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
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
    let lock_key = format!("catalog:{}", set_number.trim().to_ascii_lowercase());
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
    let lock_key = format!("part:{}", part_number.trim().to_ascii_lowercase());
    let _guard = state.key_locks.lock(&lock_key).await;
    let found = partcatalog::lookup_with_providers(
        &state.db,
        state.providers.parts(),
        &state.partcatalog,
        &part_number,
    )
    .await?;
    Ok(Json(found))
}

/// Serve a cached image. Public and keyless: an `<img src>` cannot usefully
/// carry a session cookie, and these are catalog pictures, not your data.
async fn catalog_image(
    State(state): State<AppState>,
    Path((kind, key)): Path<(String, String)>,
) -> ApiResult<axum::response::Response> {
    let (kind_label, kind) = match kind.as_str() {
        "set" => ("set", images::Kind::Set),
        "part" => ("part", images::Kind::Part),
        _ => return Err(ServiceError::not_found("not_found", "Not found.")),
    };
    if images::normalize_image_key(kind, &key).is_none() {
        return Err(ServiceError::bad_request(
            "invalid_image_key",
            "That image key is not valid.",
        ));
    }
    let lock_key = format!("image:{kind_label}:{key}");
    let _guard = state.key_locks.lock(&lock_key).await;

    match images::get(&state.db, &state.images, kind, &key).await? {
        Some(image) => Ok((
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
            .into_response()),
        None => Ok(StatusCode::NOT_FOUND.into_response()),
    }
}
