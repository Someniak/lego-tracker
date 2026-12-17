//! Copy (physical box) routes.
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};

use crate::error::ApiResult;
use crate::models::{CopyIn, KitId, SellIn};
use crate::services::copies;
use crate::session::CurrentUser;
use crate::state::AppState;

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/copies", get(list_copies))
        .route(
            "/copies/{id}",
            get(get_copy).patch(update_copy).delete(delete_copy),
        )
        .route("/copies/{id}/sell", post(sell_copy))
        .route("/copies/{id}/unsell", post(unsell_copy))
}

#[derive(serde::Deserialize)]
struct CopyQuery {
    kit_id: Option<i64>,
    include_sold: Option<bool>,
}

async fn list_copies(
    State(state): State<AppState>,
    user: CurrentUser,
    Query(q): Query<CopyQuery>,
) -> ApiResult<impl IntoResponse> {
    let rows = copies::list_copies(
        &state.db,
        user.id,
        q.kit_id.map(KitId::new),
        q.include_sold.unwrap_or(false),
        false,
    )
    .await?;
    Ok(Json(rows))
}

pub(super) async fn list_kit_copies(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<impl IntoResponse> {
    // Includes sold copies: the kit detail screen is the ledger for that set.
    let rows = copies::list_copies(&state.db, user.id, Some(KitId::new(id)), true, false).await?;
    Ok(Json(rows))
}

async fn get_copy(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(copies::get_copy(&state.db, user.id, id).await?))
}

pub(super) async fn create_copy(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(kit_id): Path<i64>,
    Json(input): Json<CopyIn>,
) -> ApiResult<impl IntoResponse> {
    let copy = copies::create_copy(&state.db, user.id, KitId::new(kit_id), input).await?;
    Ok((StatusCode::CREATED, Json(copy)))
}

async fn update_copy(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(input): Json<CopyIn>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(
        copies::update_copy(&state.db, user.id, id, input).await?,
    ))
}

async fn sell_copy(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
    Json(input): Json<SellIn>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(
        copies::sell_copy(&state.db, user.id, id, input).await?,
    ))
}

async fn unsell_copy(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(copies::unsell_copy(&state.db, user.id, id).await?))
}

async fn delete_copy(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(id): Path<i64>,
) -> ApiResult<impl IntoResponse> {
    copies::delete_copy(&state.db, user.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
