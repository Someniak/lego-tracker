//! Kit routes.
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};

use crate::error::ApiResult;
use crate::models::{KitId, KitIn};
use crate::services::{catalog, kits, pricing};
use crate::session::CurrentUser;
use crate::state::AppState;

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/kits", get(list_kits).post(create_kit))
        .route("/kits/themes", get(list_themes))
        .route(
            "/kits/{id}",
            get(get_kit).put(update_kit).delete(delete_kit),
        )
        .route(
            "/kits/{id}/copies",
            get(super::copies::list_kit_copies).post(super::copies::create_copy),
        )
        .route("/kits/{id}/prices", get(get_kit_prices))
        .route("/kits/{id}/refresh-details", post(refresh_kit_details))
}

#[derive(serde::Deserialize)]
struct KitQuery {
    q: Option<String>,
    theme: Option<String>,
    sort: Option<String>,
}

async fn list_kits(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<KitQuery>,
) -> ApiResult<impl IntoResponse> {
    let rows = kits::list_kits(
        &state.db,
        user.id,
        q.q.as_deref(),
        q.theme.as_deref(),
        q.sort.as_deref().unwrap_or("set"),
    )
    .await?;
    Ok(Json(rows))
}

async fn list_themes(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(kits::list_themes(&state.db, user.id).await?))
}

async fn get_kit(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(
        kits::get_kit(&state.db, user.id, KitId::new(id)).await?,
    ))
}

async fn get_kit_prices(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(
        pricing::kit_history(&state.db, user.id, KitId::new(id)).await?,
    ))
}

async fn refresh_kit_details(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(
        catalog::refresh_kit(
            &state.db,
            state.providers.catalog(),
            user.id,
            KitId::new(id),
        )
        .await?,
    ))
}

async fn create_kit(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(input): Json<KitIn>,
) -> ApiResult<impl IntoResponse> {
    let kit = kits::create_kit(&state.db, user.id, input).await?;
    Ok((StatusCode::CREATED, Json(kit)))
}

async fn update_kit(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(input): Json<KitIn>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(
        kits::update_kit(&state.db, user.id, KitId::new(id), input).await?,
    ))
}

async fn delete_kit(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<impl IntoResponse> {
    kits::delete_kit(&state.db, user.id, KitId::new(id)).await?;
    Ok(StatusCode::NO_CONTENT)
}
