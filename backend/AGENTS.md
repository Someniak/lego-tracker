# Backend conventions (Rust / Axum / SQLite)

Rules for anything under `backend/`. Repo-wide context is in [`../AGENTS.md`](../AGENTS.md).

## Layout

- `src/lib.rs` — module map. Everything is exposed as a library so `tests/` can build the real router against a temp database; `src/main.rs` is the thin binary.
- `src/api.rs` — the route table and the SPA fallback. Handlers only.
- `src/services/` — one module per domain (`kits`, `copies`, `parts`, `stats`, `accounts`, `catalog`, `partcatalog`, `export`). All domain rules live here.
- `src/catalog.rs` — the keyless set lookup: fetches and parses the public Brickset page. Knows the wire, not your collection.
- `src/images.rs` — the permanent image cache. Fetches set and part pictures from keyless CDNs **once** and stores the bytes in SQLite. Part images are keyed by part number + colour **name**; see the namespace rule below.
- `src/partcatalog.rs` — keyless part names: downloads Rebrickable's public parts list, parses it as CSV, and decompresses it explicitly. The wire only; `services/partcatalog.rs` owns the caching.
- `src/bricklink.rs` — the optional BrickLink API client (OAuth 1.0a). Nothing needs it; the keyless catalog covers the same ground.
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
- **Third-party clients never gate the app.** The catalog is keyless: there is no "not configured" path, no 503, and a fresh install has the feature. BrickLink credentials are optional and nothing requires them.
- **Cache forever, and cache the misses.** Catalog answers and image bytes are stored permanently with no TTL — a set's facts do not change, and the price fields are explicitly a snapshot. A missing image is recorded as `missing = 1` so three CDNs are not re-asked on every page load. Validate input *before* spending a request.
- **Colour ids are not interchangeable.** BrickLink's `ItemImage/PN/<id>/` and Rebrickable's `media/parts/ldraw/<id>/` count colours differently — `4` is Orange on one and Red on the other, `11` is Black and Light Turquoise. Because image bytes are cached forever, an id used in the wrong namespace caches a real photo of the wrong colour *permanently*. So part images are requested by colour **name** (`part:3001:red`) and resolved through the single table in `images::colour_id`, which carries the complete Rebrickable list (273 colours; those ids are LDraw codes). Only the LDraw namespace is asked. An unknown colour falls back to the neutral `9999` render, never to a guessed id; a colour whose id the CDN has no render for lands there too, which is the honest answer. Migration `0004` purged the rows the old id-based keys produced.
- **Part numbers are normalised before they reach a URL.** `images::normalize_part_number` restricts them to LDraw-safe characters and lowercases them — the CDN is case-sensitive and `3062B` is a 404 where `3062b` is not. It is a path-traversal guard as well, the same way `catalog::normalize_set_number` is.
- **A spreadsheet is a second view of the same truth, not a second opinion.** `services/export.rs` calls the same `stats` / `kits` / `copies` / `parts` functions the screens call, so the workbook cannot disagree with the dashboard. Its totals are written as **values with a note**, never as `=SUM()` formulas: Excel would recompute a formula against whatever the reader did to the rows and produce a number we never claimed. Money leaves cents exactly once, in `money()`. Building the workbook is CPU-bound, so it runs in `spawn_blocking`.
- **Money and catalog facts stay separate.** A lookup fills in what the catalog knows. It must never overwrite the collector's retail price or notes — see `services/catalog.rs::to_import`. The catalog's RRP goes only into an empty price field.
- **Parsing a page is a contract.** `catalog.rs` reads the details block as `<dt>`/`<dd>` pairs, not as prose, and recognises the site's 200-with-an-apology for an unknown set. If the markup changes, a test fixture and the live probe (`examples/catalog_probe.rs`) are how you find out.
- **Bulk data is fetched, not vendored.** The parts list is a 1 MB CSV that Rebrickable publishes, but their docs say to review the Terms for "restrictions/allowed use of the API and the data it provides", and that page is not machine-readable. Reading it over HTTP when a collector needs a row is ordinary use; copying 65,057 rows into this repository is redistribution, which is a different claim. So `partcatalog.rs` fetches, and `services/partcatalog.rs` caches the body **and** each resolved row permanently — misses included, so an unknown number is not re-scanned.
- **A `.csv.gz` may not be decompressed for you.** The CDN serves it as `application/octet-stream` with no `Content-Encoding`, so `into_string()` returns 1 MB of gzip bytes as if they were UTF-8 and every lookup silently answers "not found". `partcatalog::inflate` checks the `1f 8b` magic and inflates explicitly, passing a plain body through unchanged. Any new bulk source needs the same treatment.

## Tests

- `cargo test` runs both suites. `tests/api.rs` drives the real router over HTTP against a temp-file SQLite database and asserts on the JSON, which is the only way to know the dashboard and the list screens agree.
- New behaviour gets a test that exercises it end to end: creation, the effect on `/api/stats`, and the rejection path.
- `tests/bricklink_client.rs` and `tests/catalog_client.rs` run the real clients against a **fake upstream** (`TcpListener` on port 0). Point a client at it with `BrickLink::new(…, base_url)` / `catalog::Source::new(base_url)` — never `std::env::set_var`, which is a data race across the parallel test threads.
- No test touches the network. Everything is in-process. `examples/live_probe.rs` and `examples/catalog_probe.rs` are the ones that do, run by hand, not by `cargo test`.
- `services/export.rs` is tested by asserting the bytes start with the `PK` zip magic — that is what distinguishes a real `.xlsx` from HTML or a CSV in disguise, which is the failure that makes Excel show a repair prompt.
