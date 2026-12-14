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
 *   * `bricklink` — the optional BrickLink API client (OAuth 1.0a + cache)
 *   * `catalog`  — keyless set lookup: parses the public Brickset page
 *   * `prices`   — the public price sources, and the order they are asked in
 *   * `images`   — permanent image cache (set and part pictures, stored as bytes)
 *   * `partcatalog` — keyless part names: reads Rebrickable's public parts list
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
pub mod bricklink;
pub mod catalog;
pub mod error;
pub mod images;
pub mod models;
pub mod partcatalog;
pub mod prices;
pub mod services;
pub mod session;
pub mod state;
