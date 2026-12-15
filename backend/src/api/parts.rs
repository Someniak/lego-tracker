//! Loose-part routes.
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, patch};
use axum::{Json, Router};

use crate::error::ApiResult;
use crate::models::{PartAdjustIn, PartIn};
use crate::services::parts;
use crate::session::CurrentUser;
use crate::state::AppState;

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/parts", get(list_parts).post(create_part))
        .route(
            "/parts/{id}",
            get(get_part).put(update_part).delete(delete_part),
        )
        .route("/parts/{id}/adjust", patch(adjust_part))
}

#[derive(serde::Deserialize)]
struct PartQuery {
    q: Option<String>,
    category: Option<String>,
}

async fn list_parts(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<PartQuery>,
) -> ApiResult<impl IntoResponse> {
    let rows = parts::list_parts(&state.db, user.id, q.q.as_deref(), q.category.as_deref()).await?;
    Ok(Json(rows))
}

async fn get_part(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(parts::get_part(&state.db, user.id, id).await?))
}

async fn create_part(
    State(state): State<AppState>,
    user: CurrentUser,
    Json(input): Json<PartIn>,
) -> ApiResult<impl IntoResponse> {
    let part = parts::create_part(&state.db, user.id, input).await?;
    Ok((StatusCode::CREATED, Json(part)))
}

async fn update_part(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(input): Json<PartIn>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(
        parts::update_part(&state.db, user.id, id, input).await?,
    ))
}

async fn adjust_part(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(input): Json<PartAdjustIn>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(
        parts::adjust_part(&state.db, user.id, id, input.delta).await?,
    ))
}

async fn delete_part(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<impl IntoResponse> {
    parts::delete_part(&state.db, user.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
