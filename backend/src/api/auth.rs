//! Account and session routes.
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use axum_extra::extract::cookie::CookieJar;
use serde_json::json;

use crate::error::ApiResult;
use crate::models::{LoginIn, OwnerId, RegisterIn, UserOut};
use crate::services::accounts;
use crate::session::{self, CurrentUser};
use crate::state::AppState;

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/auth/register", post(register))
        .route("/auth/login", post(login))
        .route("/auth/logout", post(logout))
        .route("/auth/registration-open", get(registration_open))
        .route("/me", get(me))
}

async fn registration_open(State(state): State<AppState>) -> ApiResult<impl IntoResponse> {
    let open = accounts::count_users(&state.db).await? == 0;
    Ok(Json(json!({ "open": open })))
}

async fn register(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(input): Json<RegisterIn>,
) -> ApiResult<impl IntoResponse> {
    let user = accounts::register(&state.db, input).await?;
    // Registering logs you in: the only account that can ever register is the
    // instance's owner, so a redirect through the login form is pure friction.
    let token = session::create_session(&state, OwnerId::new(user.id)).await?;
    let jar = jar.add(session::session_cookie(&state, token));
    Ok((StatusCode::CREATED, jar, Json(user)))
}

async fn login(
    State(state): State<AppState>,
    jar: CookieJar,
    Json(input): Json<LoginIn>,
) -> ApiResult<impl IntoResponse> {
    let email = accounts::normalise_email(&input.email);
    state.login_limiter.check(&email)?;
    let user = match accounts::authenticate(&state.db, input).await {
        Ok(user) => {
            state.login_limiter.reset(&email);
            user
        }
        Err(err) => {
            if err.code() == "not_authenticated" {
                state.login_limiter.record_failure(&email);
            }
            return Err(err);
        }
    };
    let token = session::create_session(&state, OwnerId::new(user.id)).await?;
    let jar = jar.add(session::session_cookie(&state, token));
    Ok((jar, Json(user)))
}

async fn logout(State(state): State<AppState>, jar: CookieJar) -> ApiResult<impl IntoResponse> {
    if let Some(token) = session::token_from_jar(&state, &jar) {
        session::delete_session(&state, &token).await?;
    }
    let jar = jar.add(session::cleared_cookie(&state));
    Ok((jar, StatusCode::NO_CONTENT))
}

async fn me(user: CurrentUser) -> Json<UserOut> {
    Json(UserOut {
        id: user.id.get(),
        email: user.email,
        name: user.name,
    })
}
