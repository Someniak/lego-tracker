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

- **Kubernetes Helm chart and deployment guide** — `charts/lego-tracker` renders
  a single-replica Deployment, Service, PVC, Secret, probes and optional Ingress
  with TLS, security contexts and resource limits; `docs/KUBERNETES.MD` covers
  install, secrets, backups/restore and single-writer constraints. CI lints and
  templates the chart.
- **Password change** — Settings now has a **Change password** form backed by
  `POST /api/auth/password`. It re-verifies the current password, applies the
  same character-based policy, rejects reusing the current password, revokes
  every session for the account, and issues a fresh cookie so the caller stays
  signed in while other devices are signed out.
- **Strix SARIF tracking and operations runbooks** — an optional manual/weekly
  workflow runs Strix and uploads filtered actionable SARIF to GitHub Code
  Scanning (raw `strix_runs/` stays local/gitignored); docs now cover uptime
  checks, log rotation/aggregation, OOM/restart/backup alerts, restore drills
  and the pre-upgrade backup checklist.
- **Security headers and request guards** — every SPA, API, error and image
  response now carries a restrictive Content-Security-Policy, `nosniff`,
  `Referrer-Policy`, `Cross-Origin-Opener-Policy` and `X-Frame-Options`; catalog
  refresh and image-cache GETs reject cross-site requests, and the SPA refreshes
  through `POST /api/catalog/set/{number}/refresh`.
- **Bounded inputs and image downloads** — copy quantities, kit counts, money
  fields, provider settings and secret lengths are capped before persistence,
  aggregate arithmetic uses saturating SQLite/Rust operations, and image
  downloads over 5 MiB (including gzip-expanded bodies) are rejected before
  caching.
- **Production TLS and image delivery** — production Compose puts a Caddy
  reverse proxy in front of the internal app container, with explicit
  certificate, public ACME or persistent self-signed local CA fallback modes,
  HSTS, memory limits and log rotation. A pinned GitHub Actions release workflow
  builds the runtime image and publishes it to GHCR on `v*` tags and manual runs.
- **Production backup and restore targets** — `make server-backup` takes a
  mode-0600 `sqlite3 .backup` snapshot from the running prod container, and
  `make server-restore BACKUP=...` restores it safely after removing stale
  WAL/SHM sidecars.
- **In-app provider settings** — the new condensed **Settings** page
  (`/settings`, backed by authenticated `GET`/`PUT /api/settings`) lets you
  update every optional provider option without editing env files or
  restarting: Brickset API keys, public price fallback and gap, Rebrickable and
  BrickOwl keys, BrickOwl country, all four BrickLink OAuth values, and
  advanced endpoint overrides for each provider plus the image CDN host. Every
  field is clearly optional; keyless public fallbacks keep working. Secrets are
  write-only: GET/PUT return only configured status and source (`app` /
  `environment` / `none`) plus the Brickset key count, never a value; the form
  starts secret inputs blank and clears them after saving. Absent fields stay
  unchanged, blank secret fields keep the saved value, an explicit Remove
  action sends an empty secret to delete the app override and fall back to the
  environment, and a zero public gap is rejected before any write. Values
  persist in the new SQLite `app_settings` table (migration `0015`), override
  matching environment variables, and a successful save rebuilds the live
  provider registry and image host override immediately.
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
  `REBRICKABLE_API_KEY` (set facts) and `BRICKOWL_API_KEY` (prices) prefer those
  official APIs, while the public Brickset page and BrickOwl catalog page remain
  keyless fallbacks. Brickset prices use its public-page provider while
  BrickLink supplies only its image CDN. Public scrapers are paced, and a
  failed API provider falls through instead of blocking a lookup.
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
  and drive Worth now. Brickset and BrickOwl form the price chain, with a keyed
  BrickOwl API preferred and public pages as fallbacks; when the mean is used,
  each set’s market estimate is the mean of the figures they provide.
  Introduction is never averaged in the price cache.
- **Price cache, provenance and rescans** — opening the Dashboard spends no
  requests and works offline. Missing cached quotes read as “no price”, never €0;
  quotes older than 30 days are still used as the last known value and flagged so
  the Dashboard says how many sets need a fresh quote. **Update prices** in the
  Collection header's Actions menu is the explicit action; a full rescan is
  sequential with pauses and has a two-minute timeout. While it runs the shared
  `PriceScanStatus` block shows live progress from `/api/pricing/refresh-status`
  (progress bar, completed and total sets, current set, APIs queried,
  refreshed/no-price/failed counts), then the final report on both Collection
  and Dashboard. Results keep `refreshed`, `unpriced`, `failed` and `refused`
  separate so a blocked source visibly narrows the mean.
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

- **Mermaid architecture views and diagram CI** — `docs/ARCH.MD` now documents
  system context, application, runtime, deployment, CI/CD, observability,
  operations, data model and key flows as Mermaid diagrams with committed `.mmd`
  sources and rendered SVGs under `docs/arch/`; `make diagrams` renders them and
  `.github/workflows/diagrams.yml` checks PRs and refreshes `main`.
- **CI dependency audit** — CI now installs pinned `cargo-audit` 0.22.1 and
  audits `backend/Cargo.lock`, failing the gate on advisory-flagged crates.
- **Hosted Renovate app** — removed the self-hosted
  `.github/workflows/renovate.yml` workflow and its `RENOVATE_TOKEN` setup;
  dependency updates now run through the GitHub-hosted Renovate App using the
  same [`renovate.json`](renovate.json) config.
- **Brickset API key pool** — `BRICKSET_API_KEYS` accepts a comma-separated list
  of additional Brickset API keys combined with `BRICKSET_API_KEY`. Requests
  rotate round-robin through the pool; a key that returns `API limit exceeded`
  or HTTP 429 is skipped for 60 minutes while the next key answers, and when all
  keys are cooling the catalog reports `catalog_rate_limited`. The public
  Brickset price capability is disabled whenever any key is configured.
- **Kit page actions menu** — the kit detail header now has an **Actions** menu
  with **Refresh prices** and **Refresh set details**; the standalone Update
  price button is removed from the Market prices header. Refresh set details
  calls `POST /api/kits/{id}/refresh-details` to re-read the catalog and fill
  missing facts/retail price while preserving recorded prices and notes.
- **Missing retail prices fall back to public Brickset** — catalog lookups fill
  a missing RRP from the Brickset public page when the keyed API fails or returns
  no `LEGOCom` price, and price rescans fetch that standalone RRP for kits with
  no recorded retail without adding public market figures to the mean. The page
  parser also accepts `RRP (inflated)` only as an estimated fallback.
- **Update existing entries action** — the Collection **Actions** menu adds
  **Update existing entries** (`POST /api/catalog/refresh-existing`), refreshing
  live kits' catalog facts and missing retail prices while preserving recorded
  retail prices and notes; cached pages are re-read only when they lack a needed
  RRP.
- **Copies can be marked as gifts** — Add/Edit copy and the Add kit copy section
  now offer **Received as a gift**. Gift copies ignore the Paid field and use
  the set's retail price as their cost basis for gain (`paid_source = "gift"`)
  instead of reading as an artificial full-value gain against €0; copy rows show
  `gift (retail price €…)`. Migration `0014` adds `copies.is_gift` (existing
  copies default to not gifted).
- **Kit page shows the retail price** — the header stat tiles now include a
  **Retail price** tile showing the set's recorded retail price (or `—` when it
  has none), alongside You own, Pieces, Total value and Paid. The gain against
  Paid sits under **Total value** rather than Paid.
- **Actions menu moved to Collection** — **Export to Excel** and **Update
  prices** now live in the Collection header's **Actions** dropdown instead of
  the Dashboard. A shared `priceScan` store shows live scan progress and the
  final report on both Collection and the Dashboard's Current prices panel, and
  the Dashboard header no longer has its own Actions button.
- **Kit page shows a 3-day median with a trend chart and source breakdown** —
  the Market prices card now has summary tiles for New/Used medians (with
  source chips), a New/Used price-trend chart over recent snapshots with a
  custom in-chart hover tooltip (no native browser tooltip), and collapsible
  paginated history rows (5 per page, newest first) laid out in columns with
  each source's own figure on its own line. The headline uses the median of the
  latest daily close per condition over the most recent 3 calendar days,
  anchored to the newest snapshot.
- **Price history rows are stacked** — each snapshot now puts its date/time,
  source(s), New value and Used value on separate lines instead of squeezing
  date, sources and both prices onto one row.
- **Opt-in public Brickset price fallback** — `BRICKSET_PUBLIC_PRICES=true`
  re-enables the public Brickset page for missing New/Used conditions even when
  `BRICKSET_API_KEY` is set. It is only asked when keyed providers leave a
  condition uncovered, paced at 3000 ms by default (`BRICKSET_PUBLIC_GAP_MS`),
  and a 429 enters a 15-minute cooldown; this reduces but cannot guarantee
  avoiding Brickset's server-side rate limits.
- **BrickOwl price-history fallback for missing conditions** — when current
  availability has no EUR lot for New or Used, the keyed BrickOwl provider reads
  `catalog/price_history` (`current_average_new/used`, reported in GBP) and
  converts via the cached ECB daily GBP/EUR reference rate. The country code
  remains shipping-only and does not alter price_history currency.
- **Optional BrickLink API price guide** — with all four OAuth 1.0a
  `BRICKLINK_*` credentials set, the keyed BrickLink API provider asks the
  official sold price guide in EUR for New and Used values and combines it with
  the other keyed price sources. The public BrickLink page is still never used
  for prices and remains an image-CDN fallback.
- **Optional Brickset API is back for catalog facts and launch RRP** —
  `BRICKSET_API_KEY` enables the keyed Brickset API (`getSets`) for set facts and
  RRP, preferred ahead of the Rebrickable API and the public Brickset page;
  `BRICKSET_API_BASE_URL` overrides its base URL for fixtures. It also replaces
  the public Brickset price source with the API's `LEGOCom` RRP (the API has no
  current New/Used values) so price rescans stop hitting the rate-limited public
  page. Current market prices still come from the keyed BrickOwl API (or the
  public price fallbacks when no keyed source answers).
- **Keyed BrickOwl is the preferred price source** — price lookups ask keyed
  providers first and skip public fallbacks for a set once the keyed API supplies
  a market figure. With `BRICKOWL_API_KEY`, normal rescans query Rebrickable
  (catalog facts) and BrickOwl (prices) APIs only; Brickset's public page is a
  fallback when BrickOwl has no figure, so it no longer produces rate-limit
  warnings during a normal rescan.
- **New kits fetch their price automatically** — saving a new kit from the Add
  kit form now calls that set's price refresh by default, overlapped with adding
  its optional first copy; a price failure is reported in the toast but never
  blocks saving the kit.
- **Compact price summary on the kit page** — current New/Used prices, snapshot
  time and **Update price** sit in one header row instead of large tiles.
  History rows are denser, repeat shared sources once, and keep only the latest
  three snapshots visible with older ones behind an **Earlier snapshots**
  disclosure.
- **BrickLink is image-only** — removed BrickLink's price capability and public
  catalog-page fetching. Its page carries no server-rendered prices (they load
  from authenticated AJAX), so it only added a request and a refusal to every
  rescan. Price rescans now ask only Brickset and BrickOwl; BrickLink remains as
  a keyless image-CDN fallback.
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
  one **Actions** dropdown on the Collection page. Removed duplicate combined-value and
  snapshot cards, the separate Collection-value heading band, the old prices popup.
  `/api/stats` now reports `total_spent_known` and
  per-condition `spent_cents` / `spent_known` to support the reconciled prices
  panel.
- **Loose parts removed** — the app now tracks sets only. Removed the Loose-parts
  tab/route, bulk-part rows, quantity steppers, `/api/parts`, part-name lookup,
  part images and their caches/providers, part totals from stats/dashboard/export,
  and the `Loose parts` workbook sheet. Migration `0011` drops the part tables and
  purges cached part images; historical migrations remain untouched.
- **Prices moved onto the Dashboard** — removed the standalone Prices navigation
  tab/route and the per-set table/search/sort/row-rescan. The Dashboard owns the
  current-prices tiles; the **Update prices** action (with visual scan status)
  lives in the Collection header's Actions menu, backed by the owner-scoped
  `/api/pricing/refresh-status` endpoint reporting real progress while a full
  rescan is running.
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
- **Non-public provider APIs limited to Rebrickable and BrickOwl** — removed the
  unused BrickLink credential variables and the optional BrickLink/Brickset API
  clients (`BRICKSET_API_KEY`, `BRICKSET_API_BASE_URL`); added the keyed BrickOwl
  API provider (`BRICKOWL_API_KEY`) for prices while Brickset stays on its public
  page and BrickLink supplies only its image CDN.
- **Concurrent price rescans with live API visibility** — full rescans now keep
  up to 12 set lookups in flight while each provider's pacer still spaces its
  own requests, and the progress endpoint reports the in-flight sets with their
  numbers and titles plus which APIs were queried and how many are active; the
  Dashboard displays them live.
- **Price history and per-set prices** — each rescan appends its market quote to
  `price_history` (backfilled from `price_cache` in migration `0013`) and an
  empty rescan never wipes the last known price. The individual kit page now
  shows the latest sealed/opened market prices plus the retained history via
  `GET /api/kits/{id}/prices`, with an **Update price** action for that set.

### Fixed

- **Production bootstrap rejects the example password** — startup now fails
  clearly if `BOOTSTRAP_PASSWORD` is still the placeholder from
  `prd.env.example`, before any account is created; the dev default remains
  valid locally.
- **Dependency advisories cleared** — upgrade sqlx to 0.9.1 and the Rust
  toolchain to 1.94, moving `libsqlite3-sys` to 0.40.0 with bundled SQLite
  ≥ 3.54 (CVE-2026-119375) and dropping `rsa` from the lockfile because sqlx's
  MySQL RSA support is optional. The audited dynamic query strings use
  `sqlx::AssertSqlSafe` for sqlx 0.9's safer SQL API.
- **Login hardening and credential-safe logs** — the unauthenticated login
  endpoint now validates email length/shape (254-byte cap) and caps request
  bodies at 16 KiB, the failed-login limiter keys fixed-size SHA-256 digests
  with a bounded live-key map, and admission reserves in-flight slots atomically
  so concurrent bursts cannot bypass the five-attempt window. Provider transport
  errors and URLs are logged redacted (no query strings, userinfo or raw `ureq`
  error messages), so saved Brickset/BrickOwl/Rebrickable/BrickLink credentials
  never reach server logs.
- **Missing market conditions read as unknown, not blank** — once a price
  snapshot has been fetched, a missing New or Used figure now shows **Unknown**
  with an explanatory tooltip in both the current summary and history values.
  History rows name only the source(s) behind the snapshot (for example
  `BrickOwl`), without repeating the condition labels.
- **BrickOwl keyed prices parse the real availability shape** — BrickOwl's
  coarse `con` is only `new`/`used`; the set condition lives in `lot_condition`
  (`news`, `newc`, ...). The kinds now identify `New (Sealed)` and `New
  (Complete)` lots from that field, and availability requests ask for up to 300
  lots so a full page of EUR lots is not missed.
- **Brickset backs off after a rate limit** — a Brickset `429` now puts that
  provider into a 60-second cooldown, so a rescan reports it as refused instead
  of spending every remaining set against the same wall; BrickOwl can still
  price those sets.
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
