/** LEGO Tracker — a personal collection tracker.
 *
 * Axum + SQLite backend serving a Svelte SPA from the same origin. The SPA is
 * built into `frontend/dist` and served as static files, so cookies are
 * first-party and there is no CORS surface at all.
 *
 * Module map:
 *   * `api`      — the route table and the SPA fallback
 *   * `auth`     — password hashing + session tokens
 *   * `session`  — the `CurrentUser` extractor and cookie helpers
 *   * `integrations` — external APIs, public scrapers and wire parsers
 *   * `images`   — permanent image cache (set and part pictures, stored as bytes)
 *   * `repositories` — persistence: every SQL query and row mapping
 *   * `models`   — row + wire types
 *   * `services` — domain logic (kits, copies, parts, stats, accounts)
 *   * `state`    — the pool + configuration
 *   * `error`    — `ServiceError` and the `{"error":{code,message}}` envelope
 *
 * Exposed as a library so the integration tests in `tests/` can build the real
 * router against a temp database; `main.rs` is the thin binary on top.
 *
 * Every state-changing request is scoped by `owner_id`, which comes from the
 * session — never from the request body.
 */
pub mod api;
pub mod auth;
pub mod error;
pub mod images;
pub mod integrations;
pub mod models;
pub mod repositories;
pub mod services;
pub mod session;
pub mod state;

// Compatibility aliases for the old top-level module paths. New code should use
// `lego_tracker::integrations::{brickset_page, price_pages, part_csv, bricklink_api}`.
pub use integrations as providers;
pub use integrations::bricklink_api as bricklink;
pub use integrations::brickset_page as catalog;
pub use integrations::part_csv as partcatalog;
pub use integrations::price_pages as prices;
