# Changelog

This file records user-visible changes to LEGO Tracker, newest first. It follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
[Semantic Versioning](https://semver.org/). No versions are tagged yet, so the
current work sits under **Unreleased**.

## The short version

- **Accounts and collection** — one-collector login, kits and physical copies,
  sold history and dashboard totals.
- **Keyless catalog** — set details and box pictures fetched on demand and
  cached locally with no account or API key.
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
- **Dashboard totals** — pieces, collection worth, spent, sold and net figures,
  all derived from live copies by the same backend rules as the collection
  lists.
- **Keyless set catalog lookup** — type a set number to fill name, theme, year,
  pieces, minifigs, RRP and current New/Used market value from Brickset’s public
  page. No account, API key or configuration is required. A lookup only fills
  empty price/notes fields and never overwrites entered money; catalog fact
  fields stay locked while lookup is available and unlock for manual entry only
  when Fetch details recovers nothing (or the catalog is unavailable).
- **Provider layer with optional keyed APIs** — external sources implement one
  shared `Provider` interface with dynamic capabilities and identity. Optional
  `BRICKSET_API_KEY` and `REBRICKABLE_API_KEY` credentials prefer the Brickset and
  Rebrickable APIs for set facts, while the public Brickset page remains the
  keyless fallback. BrickLink and BrickOwl prices use public-page providers.
  Public scrapers are paced, and a failed keyed API falls through instead of
  blocking a lookup.
- **Permanent catalog and picture cache** — sets, misses and image bytes are
  stored in SQLite forever with no TTL. Pictures are served from the app’s own
  origin, work offline, and are fetched once per set or image. Set numbers are
  normalised (`10305` → `10305-1`) so CDN requests and cache keys agree.
- **Box pictures on the collection and kit pages** — the collection grid and
  kit detail page show the cached set image; a missing render falls back to a
  brick glyph rather than a broken image or a repeated request. Click any set
  picture to expand it full-screen; click the image or backdrop, press Escape,
  or use the close button to dismiss it with focus returned to the thumbnail.
- **Collection list view** — the Collection screen toggles between the picture
  grid and a dense, remembered list showing set number, name, theme, year,
  minifigs, pieces owned/set, condition, RRP, paid, worth, notes and the latest
  New/Used market estimate with its as-of/stale state.
- **Current prices** — the Dashboard’s **Current prices** panel splits
  **Collection worth** into sealed today and opened today, and shows each
  column against **Paid** (recorded purchase price, else RRP) with its amount and
  percentage gain. The combined value is shown once in the top stat strip rather
  than repeated; adding sealed + opened reconciles with Collection worth and
  Spent on kits. The latest per-set New/Used figures live in the Collection list
  and drive Worth now. Brickset, BrickOwl and BrickLink are all asked and each
  set’s market estimate is the mean of the figures they provide; introduction
  is never averaged in the price cache.
- **Price cache, provenance and rescans** — opening the Dashboard spends no
  requests and works offline. Missing cached quotes read as “no price”, never €0;
  quotes older than 30 days are still used as the last known value and flagged so
  the Dashboard says how many sets need a fresh quote. **Update prices** on the
  Dashboard is the explicit action; a full rescan is sequential with pauses and
  has a two-minute timeout. While it runs the Dashboard shows live progress from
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
  Summary, Sets and Copies sheets. Totals are values, not formulas;
  money cells are numeric; sold copies stay in the file dimmed and marked
  `Sold` while excluded from worth; sets with no copy show `Not owned`.
- **Favicon** — the browser tab uses the nav wordmark: a yellow rounded square
  with the red brick glyph.

### Changed

- **`dev.env` is actually loaded in development** — copy `dev.env.example` to
  the gitignored `dev.env` to set optional API keys or fixture base URLs.
  `make dev` / `make dev-up` load it through Compose's optional `env_file`, and
  `make run-backend` sources it when present. Without `dev.env` the keyless
  fallbacks still work as before.
- **Dashboard is the first nav item and owns Current prices** — moved Dashboard
  ahead of Collection in the main navigation. The Dashboard renders as a light
  Grafana-style board: a five-panel stat strip (worth, spent, sets, pieces,
  sold), the Current prices panel (sealed/opened columns against Paid,
  fresh-quote notice and live scan status), then worth-by-theme and
  by-condition panels. **Export to Excel** and **Update prices** are combined in
  one Dashboard **Actions** dropdown. Removed duplicate combined-value and
  snapshot cards, the separate Collection-value heading band, Collection Actions
  menu and prices popup. `/api/stats` now reports `total_spent_known` and
  per-condition `spent_cents` / `spent_known` to support the reconciled prices
  panel.
- **Loose parts removed** — the app now tracks sets only. Removed the Loose-parts
  tab/route, bulk-part rows, quantity steppers, `/api/parts`, part-name lookup,
  part images and their caches/providers, part totals from stats/dashboard/export,
  and the `Loose parts` workbook sheet. Migration `0011` drops the part tables and
  purges cached part images; historical migrations remain untouched.
- **Prices moved onto the Dashboard** — removed the standalone Prices navigation
  tab/route and the per-set table/search/sort/row-rescan. The Dashboard owns the
  current-prices tiles and **Update prices** action with visual scan status,
  backed by the owner-scoped `/api/pricing/refresh-status` endpoint reporting
  real progress while a full rescan is running.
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

- **New copies default to sealed** — Add kit (Add a copy now), Add/Edit copy and
  pasted-list import all start with Sealed selected instead of Complete; the
  user can still switch condition explicitly.
- **Bulk import looks up details before saving** — after a short debounce, each
  pasted number is fetched sequentially and its row shows the thumbnail, name,
  theme/year, pieces and retail price with **Ready**, **Not in the catalog** or
  lookup-failed status. **Import N sets** saves only the ready matches, reusing
  the fetched facts without another catalog request; retries after a run
  re-read the catalog, and a saved-kit copy failure retries only the copy. A
  **No copies** choice imports the kits without adding boxes (`POST /kits`
  only, summary says “added without a copy”). Removed the long header/condition
  helper paragraphs; guidance lives in info tooltips beside the title/label.
- **Add kit is a lookup-first wizard** — both steps share a compact `max-w-md`
  modal width. Step 1 has the two-step stepper and a single condensed search
  row: a leading magnifier icon inside the set-number input with the primary
  **Fetch details** button on the same line; results/errors span below. Enter in
  the set-number field triggers lookup (never a form submit, so no stray “A name
  is required” error). After a
  catalog hit, step 2 reuses the exact same picture/text **CatalogResultCard**
  frame without Use/Refresh (plus Notes and the optional Add a copy now panel);
  after **Enter details manually** it shows editable fields with a manual-entry
  note. Step 2's **Add a copy now** checkbox expands copy fields inside its own
  panel, with the footer Back button as the only return to lookup. The copy
  section keeps only the checkbox label, field labels and placeholders — no
  subtitle paragraph or permanent paid/worth explainer. Editing an existing
  kit reuses the same compact `max-w-md` modal, inline search+Fetch row and
  bordered field section, staying directly editable. Notes and copy fields are
  always editable. The
  catalog hit card is compact: a `4rem` thumbnail beside set number/name and two
  muted metadata lines, with compact action buttons in step 1 only — no
  Found/(saved) status label.
- **Copy forms no longer ask for Worth now** — removed the Worth now input from
  both the add-kit copy section and the Add/Edit copy dialog; saves send
  `value_cents: null`. Worth now is filled later from the catalog/price-scan
  market snapshot (else retail), and the **Found (saved)** label was also removed
  from the catalog match frame.
- **Money values use sans tabular figures** — `.price` now uses the UI sans with
  `tabular-nums` instead of monospace, so euro values align in columns without
  clashing with labels; set numbers stay monospace as identifiers.
- **Every condition gets its own counted tag** — a set owned in several
  conditions no longer shows only one preferred chip. `/api/kits` now returns
  `conditions` as per-condition counts, and every tag carries its own `×N`
  count. The Collection list folds the separate Owned and Condition columns
  into one Condition column so quantity and condition are read together.
- **Collection list prices are one stock-style Value cell** — bold total value,
  a tinted pill showing the signed EUR gain and percentage (`+€200.00 (+67%)`),
  compact Paid with Retail price only when it differs, and a second Market line
  with a “Last updated” date shown only when market figures exist. The pill percentage is
  `(total value − Paid) / Paid`; when Paid is €0 it shows only the gain amount
  because percentage has no base. The Dashboard Collection worth stat shows the
  same EUR gain + percentage against paid. The header reads “Value” rather than
  repeating “Total value” on every row, unknown dash-only rows are trimmed, and
  all lines keep uniform `leading-5` and an unbreakable date group. “RRP” labels
  across the UI now say “Retail price”.
- **Set counts read as sets, not boxes** — Dashboard and Collection now lead with
  the number of sets owned (including duplicates) and name distinct set numbers
  separately; the price pane captions use “sealed sets” and “opened sets”. The
  Collection list’s Owned column and the gallery card’s Pieces stat no longer
  repeat a confusing owned/per-set pieces ratio; the set metadata already
  carries pieces/set.
- **Dashboard price tiles now reconcile with collection worth and paid** — the
  tiles previously used a separate `/api/pricing` cache total (only priced sets)
  and compared against LEGO’s introduction price, so they disagreed with the
  Collection worth and Spent on kits above them. They now use the same
  latest-market/retail worth and Paid totals, with explicit zero paid kept
  distinct from unrecorded paid.
- **Paid falls back to RRP when unrecorded** — a copy's recorded purchase price
  always wins, including an explicit `€0` for a free box; only an unrecorded
  blank price falls back to the set's RRP/retail price in the collection list,
  kit detail, dashboard totals and Excel export. If neither exists Paid stays
  `—`. Imported sets show a meaningful baseline without fabricating a zero, and
  unknown paid no longer creates a fake full-worth gain.
- **Worth now follows the latest collected market data** — catalog New/Used
  figures and explicit price rescans are stored as a timestamped kit snapshot;
  a copy uses its manual appraisal, else the latest figure for its condition,
  else the set's retail price. Unknown worth shows `—` instead of €0.00, and the
  newest snapshot wins when catalog and rescan data disagree.
- **Missing pictures are quiet** — cached misses and renderless sets reuse the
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
