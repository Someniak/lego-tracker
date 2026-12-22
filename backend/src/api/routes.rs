//! Route table wiring for the API and SPA fallback.
use axum::Router;
use axum::middleware;

use crate::state::AppState;

use super::{auth, catalog, copies, export, health, kits, pricing, security, settings, spa, stats};

pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .merge(auth::router())
        .merge(kits::router())
        .merge(copies::router())
        .merge(catalog::router())
        .merge(pricing::router())
        .merge(settings::router())
        .merge(stats::router())
        .merge(export::router())
        .merge(health::router())
        .with_state(state.clone());

    Router::new()
        .nest("/api", api)
        .fallback(spa::handler)
        .layer(middleware::from_fn(security::security_headers))
        .with_state(state)
}
