//! Excel export route.
use axum::Router;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::get;

use crate::error::ApiResult;
use crate::services::export;
use crate::session::CurrentUser;
use crate::state::AppState;

pub(super) fn router() -> Router<AppState> {
    Router::new().route("/export.xlsx", get(export_xlsx))
}

/// Download the whole collection as an Excel workbook.
///
/// Authenticated like every other collection read: it contains everything you
/// own, including what you paid.
async fn export_xlsx(
    State(state): State<AppState>,
    user: CurrentUser,
) -> ApiResult<axum::response::Response> {
    let export = export::build(&state.db, user.id).await?;
    Ok((
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet".to_string(),
            ),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{}\"", export.filename),
            ),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        export.bytes,
    )
        .into_response())
}
