# Improvement backlog

Findings from a static review of the repository (no test run: `cargo`/`node` are
not installed on this host). Ordered by impact.

## Bugs / correctness

- [x] **First visit shows “Your session expired”**
  - `loadMe()` calls `GET /me`; the 401 handler in `frontend/src/lib/api.ts`
    sets `sessionExpired = true`.
  - `loadMe` never clears it on a normal logged-out load, and
    `LoginScreen.svelte` renders the expired banner whenever that flag is true.
  - Fix: only set `sessionExpired` after the app has actually had a session, or
    clear it in `loadMe()` when `/me` returns the initial 401.

- [x] **Frontend timeout handling checks the wrong error name**
  - `AbortSignal.timeout()` rejects with a `TimeoutError` (`DOMException`), not
    `AbortError`.
  - `request()` and `requestWithTimeout()` in `frontend/src/lib/api.ts` check
    only `"AbortError"`, so stalled requests report “Can’t reach the server.”
  - Fix: handle `"TimeoutError"` as well.

- [x] **Deleted kits’ copies are still readable/modifiable/exported**
  - `services/kits.rs` says copies of a soft-deleted kit stop counting because
    the kit is gone from every read.
  - `repositories/copies.rs` (`list_copies`, `find_copy`, `update_copy`,
    `sell_copy`, `unsell_copy`) filters only `c.is_deleted = 0`, never
    `k.is_deleted = 0`.
  - `GET /api/copies` returns copies of deleted kits; they appear on the Copies
    sheet of `/api/export.xlsx` while the Sets sheet omits the kit; they can
    still be edited/sold.
  - `repositories/stats.rs::sold_totals` counts sold copies from deleted kits
    even though live totals exclude them.
  - Fix: filter/check `k.is_deleted = 0` consistently in copy queries and
    `sold_totals`, or explicitly decide that sold history includes deleted kits
    and document it. Add tests for a sold copy of a deleted kit and export
    contents.

- [x] **`catalog/set` reports `fetched_at` as “now” even on cache hits**
  - `read_through()` returns `(page, from_cache)` but discards the stored
    timestamp; `to_import()` sets `fetched_at: Utc::now()`.
  - API docs say it is “When the catalog was last read, so the UI can say ‘as of
    <date>’”.
  - Fix: return the cached `fetched_at` from `read_through` / `catalog_cache`,
    or remove/rename the field.

- [x] **Single-account registration has a race**
  - `services/accounts.rs` checks `count_users() == 0`, then awaits Argon2
    hashing (~100 ms), then inserts. Two concurrent `POST /auth/register`
    requests with different emails can both pass the count check and create two
    accounts.
  - Fix: enforce in SQL, e.g. `INSERT INTO users (...) SELECT ... WHERE NOT
    EXISTS (SELECT 1 FROM users)` and check rows affected, or use a transaction
    plus a constraint/lock.

- [x] **Rescan report under-reports refused sources when all sources fail**
  - In `refresh_tracked`, if every source refuses, `ask_every_source` returns
    `Err` and the `refused` list is dropped. `refresh_all` records the set
    under `failed`, but `refused` does not name the refusing source(s).
  - Fix: return refusal metadata alongside the error, or track refusals at a
    lower level so `refused` counts remain accurate.

## Operational / maintenance

- [x] **Backup targets likely fail: `sqlite3` is not in the images**
  - `make db-shell`, `make db-backup`, and the production backup commands in
    `docs/OPS.MD` call `sqlite3`, but `docker/Dockerfile` installs only
    `ca-certificates` and `curl`. The dev backend stage also lacks it.
  - Fix: add `sqlite3` to the runtime/dev images, or provide a backup path that
    does not require the CLI.

- [x] **CI does not match the documented gates/claims**
  - `.github/workflows/ci.yml` uses unpinned actions (`actions/checkout@v4`,
    `actions/cache@v4`, `actions/setup-node@v4`,
    `dtolnay/rust-toolchain@stable`) while `AGENTS.md` and `docs/OPS.MD` say
    actions are pinned to full SHAs.
  - Local `make lint` runs only `cargo clippy`; CI also runs
    `cargo fmt --check`, so the local gate can pass while CI fails. Add a
    format check to `make lint` or a combined `make check`.
  - `docs/OPS.MD` says “or let CI build and push to GHCR”, and both
    `docs/OPS.MD` and `renovate.json` say “there is no CI in this repo” — both
    stale.
  - `docker/Dockerfile` builds with `cargo build --release` without `--locked`,
    unlike CI. Add `--locked`.

- [x] **Lock keys are not canonicalized**
  - `api/catalog.rs` locks on the raw lowercased set number, raw part number,
    and raw image key, but cache keys are normalized (`10305` → `10305-1`,
    case-preserving part numbers, lowercased image part numbers).
  - Concurrent requests for aliases of the same resource can miss the
    single-flight lock and duplicate upstream fetches/cache writes.
  - Fix: normalize first, then lock on the canonical key.

## Hardening suggestions

- [x] **Public image route / cached content types**
  - `/api/catalog/image/{kind}/{key}` is unauthenticated and can trigger
    outbound CDN fetches and grow the permanent `images` table for arbitrary
    valid keys. Same-origin `<img>` requests carry the session cookie, so
    requiring `CurrentUser` is possible if internet-exposed.
  - Add `X-Content-Type-Options: nosniff`; consider restricting cached
    `Content-Type` to raster image types (currently any `image/*`, including
    SVG, is stored and re-served from our origin).
  - Add `Cache-Control` to missing-image 404 responses so browsers do not
    re-request known misses on every page load.

- [x] **Email normalization consistency**
  - `services/accounts.rs::normalise_email` uses Unicode `to_lowercase()`, while
    the login limiter uses `to_ascii_lowercase()`. For non-ASCII addresses the
    throttle and authentication keys can diverge. Use one normalizer in both
    places.

- [x] **Cap password length**
  - No maximum password length is enforced before Argon2; a cap (e.g. 128–256
    chars) avoids hashing megabyte-scale inputs from the JSON body.
