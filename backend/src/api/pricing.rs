//! Pricing and rescan routes.
use axum::extract::{Path, State};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};

use crate::error::ApiResult;
use crate::services::pricing;
use crate::session::CurrentUser;
use crate::state::AppState;

pub(super) fn router() -> Router<AppState> {
    Router::new()
        // GET is a pure database read; the two POSTs are cache writes.
        .route("/pricing", get(price_list))
        .route("/pricing/refresh-status", get(refresh_status))
        .route("/pricing/{set_number}/refresh", post(refresh_price))
        .route("/pricing/refresh", post(refresh_all_prices))
}

async fn price_list(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<impl IntoResponse> {
    let prices = state.providers.prices();
    Ok(Json(pricing::list(&state.db, user.id, &prices).await?))
}

async fn refresh_status(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(pricing::refresh_status(&state.rescans, user.id)))
}

async fn refresh_price(
    State(state): State<AppState>,
    user: CurrentUser,
    Path(set_number): Path<String>,
) -> ApiResult<impl IntoResponse> {
    let prices = state.providers.prices();
    let row = pricing::refresh(&state.db, &prices, user.id, &set_number).await?;
    Ok(Json(row))
}

async fn refresh_all_prices(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<impl IntoResponse> {
    let permit = state.rescans.try_start(user.id).ok_or_else(|| {
        crate::error::ServiceError::conflict(
            "rescan_in_progress",
            "A full price rescan is already running.",
        )
    })?;
    let prices = state.providers.prices();
    Ok(Json(
        pricing::refresh_all(&state.db, &prices, user.id, &permit).await?,
    ))
}
