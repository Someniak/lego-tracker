# Backend conventions (Rust / Axum / SQLite)

Rules for anything under `backend/`. Repo-wide context is in [`../AGENTS.md`](../AGENTS.md).

## Layout

- `src/lib.rs` — module map. Everything is exposed as a library so `tests/` can build the real router against a temp database; `src/main.rs` is the thin binary.
- `src/api.rs` — the route table and the SPA fallback. Handlers only.
- `src/services/` — one module per domain (`kits`, `copies`, `parts`, `stats`, `accounts`, `catalog`). All domain rules live here.
- `src/bricklink.rs` — the BrickLink Store API client: OAuth 1.0a signing, the routes, the response envelope, and the SQLite response cache. Knows the wire, not your collection.
- `src/models.rs` — row types (`sqlx::FromRow`) and wire types (`serde`). When a field changes, both ends change in the same commit.
- `src/session.rs` — the `CurrentUser` extractor (authentication as a type, not a guard) and cookie helpers.
- `src/auth.rs` — Argon2id hashing and session-token hashing.
- `src/error.rs` — `ServiceError` and the `{"error":{code,message}}` envelope.
- `src/state.rs` — the pool, pragmas and configuration.
- `migrations/` — plain SQL, embedded with `sqlx::migrate!`, applied on boot.

## Rules

- **Ownership scoping.** Every read and write filters on `owner_id` from `CurrentUser`. A function that takes a `kit_id` must also take the `owner_id` and use both — an id alone is not authority.
- **Handlers are thin.** Parse, call a service, return a model. If a handler is branching, the branch belongs in the service.
- **Errors.** Return `ApiResult<T>`. Use `ServiceError::bad_request` / `conflict` / `not_found` with a stable `code`: the SPA switches on the code, never the prose. Never let a raw `sqlx::Error` reach the client — `From<sqlx::Error>` already logs it and answers `internal`.
- **Soft delete.** `is_deleted = 1`, never `DELETE`. The sold ledger and any past total depend on the rows surviving.
- **SQL.** Bind every value; the only interpolated fragment in `services/kits.rs` is an `ORDER BY` chosen from a closed set of match arms. Never build SQL from a request string.
- **Migrations.** Append a new numbered file. Never edit one that has shipped — it is already applied in someone's database.
- **Third-party clients never gate the app.** BrickLink credentials are optional: `BrickLink::from_env()` always succeeds and reports `is_configured()`. A missing or wrong credential is a `bricklink_*` domain error, not a startup failure — and never a 401, which the browser would read as "log in again".
- **Cache before you call out.** BrickLink rate-limits per day; every catalog answer goes through `bricklink_cache` and is reused for 30 days. Validate input *before* spending a request.
- **Money and catalog facts stay separate.** A lookup fills in what BrickLink knows (name, pieces, minifigs, year). It must never overwrite the collector's retail price or notes — see `services/catalog.rs::to_import`.

## Tests

- `cargo test` runs both suites. `tests/api.rs` drives the real router over HTTP against a temp-file SQLite database and asserts on the JSON, which is the only way to know the dashboard and the list screens agree.
- New behaviour gets a test that exercises it end to end: creation, the effect on `/api/stats`, and the rejection path.
- `tests/bricklink_client.rs` runs the real client against a **fake upstream** (`TcpListener` on port 0) that independently re-verifies the OAuth signature. Point the client at it with `BrickLink::new(…, base_url)` — never `std::env::set_var`, which is a data race across the parallel test threads.
- No test touches the network. Everything is in-process. `examples/live_probe.rs` is the one that does, and it is run by hand, not by `cargo test`.
