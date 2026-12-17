//! Dashboard stats route.
use axum::extract::State;
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};

use crate::error::ApiResult;
use crate::services::stats;
use crate::session::CurrentUser;
use crate::state::AppState;

pub(super) fn router() -> Router<AppState> {
    Router::new().route("/stats", get(collection_stats))
}

async fn collection_stats(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<impl IntoResponse> {
    Ok(Json(stats::collection_stats(&state.db, user.id).await?))
}
