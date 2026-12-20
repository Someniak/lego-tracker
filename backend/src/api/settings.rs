//! In-app provider settings routes. Secrets are write-only: GET returns only
//! configured/source status, never the stored values.
use axum::extract::State;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};

use crate::error::ApiResult;
use crate::services::settings::{self, SettingsUpdate};
use crate::session::CurrentUser;
use crate::state::AppState;

pub(super) fn router() -> Router<AppState> {
    Router::new().route("/settings", get(get_settings).put(update_settings))
}

async fn get_settings(
    State(state): State<AppState>,
    _user: CurrentUser,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(settings::get(&state.db).await?))
}

async fn update_settings(
    State(state): State<AppState>,
    _user: CurrentUser,
    Json(input): Json<SettingsUpdate>,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(
        settings::update(&state.db, &state.providers, &state.images, input).await?,
    ))
}
