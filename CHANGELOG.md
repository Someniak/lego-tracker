# Changelog

This file records user-visible changes to LEGO Tracker, newest first. It follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
[Semantic Versioning](https://semver.org/). No versions are tagged yet, so the
current work sits under **Unreleased**.

## The short version

- **Accounts and collection** — one-collector login, kits and physical copies,
  loose parts, sold history and dashboard totals.
- **Keyless catalog** — set details, box pictures, part names and part pictures
  fetched on demand and cached locally with no account or API key.
- **Prices, import and export** — mean prices from public sources, pasted set
  list import, and an Excel workbook that matches the app.
- **Operations and fixes** — single-container deployment, modular backend
  structure, CI and Renovate, fixed colour caching, first-copy recording and
  seeded login.

## [Unreleased]

### Added

- **Accounts and sessions** — open registration until the first account exists,
  then a single-account instance. Login, logout and registration use Argon2id
  password hashing and httpOnly session cookies with a 30-day expiry; bootstrap
  environment variables can create the first account.
- **Collection tracking** — record each kit once, then every physical copy with
  its condition (`sealed`, `complete`, `built`, `incomplete`), quantity, price
  paid, appraised value, storage location, purchase date and notes. Duplicates
  are one row with a quantity. Selling records `sold_at` so the row stays in the
  ledger while leaving the collection worth; deleting is soft and keeps history.
- **Loose parts** — track parts with name, colour, category, quantity and
  per-unit value, including inline quantity steppers for quick adjustments.
- **Dashboard totals** — pieces, collection worth, spent, sold and net figures,
  all derived from live copies and loose parts by the same backend rules as the
  collection lists.
- **Keyless set catalog lookup** — type a set number to fill name, theme, year,
  pieces, minifigs, RRP and current New/Used market value from Brickset’s public
  page. No account, API key or configuration is required. A lookup only fills
  empty price/notes fields, never overwrites entered money, and leaves every
  field editable if the catalog is unavailable.
- **Provider layer with optional keyed APIs** — external sources implement shared
  `CatalogProvider`, `PriceProvider` and `PartProvider` interfaces. Optional
  `BRICKSET_API_KEY` and `REBRICKABLE_API_KEY` credentials prefer the Brickset and
  Rebrickable APIs for set facts and part lookups, while the public Brickset page
  and Rebrickable CSV remain keyless fallbacks. BrickLink and BrickOwl prices
  use public-page providers. Public scrapers are paced, and a failed keyed API
  falls through instead of blocking a lookup.
- **Permanent catalog and picture cache** — sets, misses and image bytes are
  stored in SQLite forever with no TTL. Pictures are served from the app’s own
  origin, work offline, and are fetched once per set or image. Set numbers are
  normalised (`10305` → `10305-1`) so CDN requests and cache keys agree.
- **Box pictures on the collection and kit pages** — the collection grid and
  kit detail page show the cached set image; a missing render falls back to a
  brick glyph rather than a broken image or a repeated request.
- **Collection list view** — the Collection screen toggles between the picture
  grid and a dense, remembered list showing set number, name, theme, year,
  minifigs, pieces owned/set, condition, RRP, paid, worth, notes and the latest
  New/Used market estimate with its as-of/stale state.
- **Part name lookup** — enter a part number and use **Look up name** to fill an
  empty name and category from Rebrickable’s public parts CSV. The CSV is
  downloaded once and stored locally, with per-part cache rows including
  misses; numbered entries and missing parts are reported plainly.
- **Part pictures** — loose-part rows show colour-aware LDraw renders from the
  app’s own origin. All 273 Rebrickable colours resolve, `grey`/`gray` are
  treated as the same spelling, and unknown or renderless colours fall back to
  the neutral render instead of guessing a colour.
- **Current prices** — the Current prices popup (Collection → **Actions** →
  **View current prices**) is a compact summary of three headline figures
  (sealed today, opened today and sealed + opened), each with its own gain and
  percentage against the same boxes’ introduction price; the latest per-set
  New/Used figures live in the Collection list and drive Worth now. Brickset,
  BrickOwl and BrickLink are all asked and the shown price is the mean of the
  figures they provide; introduction is never averaged, and each figure names
  the sources behind it.
- **Price cache, provenance and rescans** — opening the popup spends no requests
  and works offline. Missing prices read as “no price”, never €0; quotes older
  than 30 days are still shown as the last known value and coverage keeps their
  age visible. **Update prices** (in the popup or the Actions menu) is the
  explicit action; a full rescan is sequential with pauses and has a two-minute
  timeout. While it runs the popup shows live progress from
  `/api/pricing/refresh-status` (progress bar, completed and total sets, current
  set, refreshed/no-price/failed counts), then the final report. Results keep
  `refreshed`, `unpriced`, `failed` and `refused` separate so a blocked source
  visibly narrows the mean.
- **Pasted list import** — paste set numbers separated by commas, semicolons,
  spaces or newlines. The preview splits the list, normalises variants, flags
  repeats, invalid entries and sets you already own before spending a lookup,
  and caps a run at 50 sets. Each row reports **Added**, **Already yours**,
  **Not in the catalog**, or a failure with its own **Retry**, adding one copy in
  the chosen condition.
- **Excel export** — **Export to Excel** downloads one `.xlsx` workbook with
  Summary, Sets, Copies and Loose parts sheets. Totals are values, not formulas;
  money cells are numeric; sold copies stay in the file dimmed and marked
  `Sold` while excluded from worth; sets with no copy show `Not owned`.
- **Favicon** — the browser tab uses the nav wordmark: a yellow rounded square
  with the red brick glyph.

### Changed

- **Prices moved into a Collection action menu** — removed the standalone Prices
  navigation tab/route and the per-set table/search/sort/row-rescan from the
  popup. Collection → **Actions** now opens a compact current-prices summary
  popup or starts **Update prices** with a visual scan status, and the new
  owner-scoped `/api/pricing/refresh-status` endpoint reports real progress while
  a full rescan is running.
- **Modular backend** — split the API into per-resource handler modules, pricing
  into models/rules/store/list/refresh, images into cache/sources/colours,
  catalog and prices into parser/source modules, kept every `mod.rs` as a thin
  declaration/re-export facade, and moved all tests into `backend/tests/` with
  no inline `#[cfg(test)]` modules. Added a `repositories/` persistence layer
  owning every SQL query, so services hold domain rules only. Grouped all
  outbound APIs, public scrapers and wire parsers under `backend/src/integrations/`
  behind the provider registry while keeping compatibility aliases for the old
  top-level module paths.
- **Single-container deployment** — one Rust Axum binary serves the JSON API
  and the built Svelte SPA on the same origin, backed by SQLite in WAL mode.
  Migrations run automatically on boot, and the database seeds the documented
  collector account.
- **Runtime and security** — password hashing runs off the async runtime so
  login and registration cannot stall other requests, including the dummy hash
  on unknown emails. Dependency advisories were cleared, including upgrading
  Vitest to remove the duplicate bundled Vite.
- **Smaller release binary** — release builds strip symbols, enable thin LTO
  and use one codegen unit, reducing binary size and resident memory.
- **CI and dependency automation** — GitHub Actions now runs the local gate
  (`cargo fmt --check`, clippy, backend and frontend tests, frontend build) on
  every pull request and push to `main`, with pinned toolchains and lockfiles.
  Renovate runs as a scheduled workflow for Cargo, npm, Docker, Compose and
  Actions dependencies; it groups related packages, requires approval for
  toolchain bumps, pins Actions to full SHAs and never automerges.
- **Form controls** — numeric count inputs hide platform spinner arrows and
  selects use one consistent chevron.
- **Provider discovery and cache cleanup** — discover provider folders at build
  time, carry provider-supplied ids and labels through price provenance and the
  UI, drop legacy module aliases, and remove the unused BrickLink client and
  always-empty catalog fields.

### Fixed

- **Worth now follows the latest collected market data** — catalog New/Used
  figures and explicit price rescans are stored as a timestamped kit snapshot;
  a copy uses its manual appraisal, else the latest figure for its condition,
  else the set's retail price. Unknown worth shows `—` instead of €0.00, and the
  newest snapshot wins when catalog and rescan data disagree.
- **Part colour cache correctness** — part images are keyed by colour name and
  resolved through the LDraw colour namespace instead of mixing BrickLink and
  Rebrickable ids, which could permanently cache a correctly rendered photo of
  the wrong colour. Every colour now resolves, and a migration removed old
  part-image cache rows while leaving set images intact.
- **Missing pictures are quiet** — cached misses and renderless parts reuse the
  brick placeholder instead of showing broken images or re-requesting on every
  render. Rate-limited or unreachable image CDNs are returned as transient errors
  rather than permanently cached as missing.
- **First copy on create** — the new-kit form can record the first copy in the
  same submit (optional and off by default). Euro values are parsed before the
  kit is saved, and a copy failure is reported separately from the kit result.
- **Seeded login** — the documented `collector@lego.local` password
  (`bricks-bricks`) works again after the README value was truncated.
- **Docker Compose paths** — compose files anchor contexts, watch paths and
  environment files to the repo root instead of resolving relative to `docker/`.
