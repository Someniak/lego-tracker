# LEGO Tracker

Track the LEGO kits you own, your pieces and what the collection is worth.
Rust (Axum + SQLite) backend, Svelte 5 SPA, shipped as a single container.

## The short version

- **Sets and boxes are separate** — enter each set once, then record every physical box with condition, quantity, price paid, value, location and sold history.
- **Keyless by default, optional APIs** — set details, prices and pictures work with no account or key; optional Brickset, Rebrickable, BrickOwl and BrickLink credentials improve the sources.
- **Cached locally forever** — catalog pages, price history and image bytes live in SQLite, so a looked-up set works offline and never re-asks a CDN for its picture.
- **Single-account and same-origin** — one collector, session cookies, no CORS, and write-only provider settings.
- **Docker everywhere** — hot-reload dev stack, or a Caddy TLS production stack pulled from GHCR.

## Run in dev

Everything runs in Docker — no host Rust/Node. Ports are published and source
changes hot-reload.

```bash
make dev          # build + start, then watch source for changes
```

| Service | URL |
| --- | --- |
| App (Vite, proxies `/api` to the backend) | http://localhost:8000 |
| API | http://localhost:8080 |

The database auto-creates and auto-migrates on boot, and seeds one account:
`collector@lego.local` / `bricks-bricks`.

API keys and fixture overrides are optional. Copy `dev.env.example` to the
gitignored `dev.env`; `make dev`, `make dev-up` and `make run-backend` load it
automatically, and the keyless public fallbacks are used when it is absent.
Every provider option and credential is also managed in the app under
**Settings** — including the public-price toggle/gap, BrickOwl country and
optional endpoint overrides. Saved keys are write-only (the UI shows
configured/source status, never the value), saving reloads providers without a
restart, and an app value overrides the matching environment variable until
removed.

```bash
make dev-up    # start detached + watch      make dev-down   # stop
make dev-logs  # tail logs                   make shell      # shell in backend
make test      # backend + frontend suites
make lint      # Rust format + clippy
```

Run `make` for the full task list.

## Run in production

```bash
cp prd.env.example prd.env    # set BOOTSTRAP_PASSWORD, WEB_PORT and TLS settings
make prod-up                  # pull the GitHub-hosted image + Caddy and start
```

Production runs the app behind a Caddy TLS reverse proxy. `WEB_PORT` (default
5001) publishes HTTPS; the app port is never exposed directly. Caddy supports
an explicit certificate, public ACME, or a persistent self-signed local CA
fallback (see [`docs/OPS.MD`](docs/OPS.MD#tls-certificates)). Version tags are
built and published to GHCR by GitHub Actions; `IMAGE_TAG` pins a release.
`npm run build` output is baked into the image and served by the Rust binary —
same origin, so cookies work with no CORS.

Deploy, TLS, backup, restore and host setup: [`docs/OPS.MD`](docs/OPS.MD).

## How the totals work

These rules are the whole app. They are implemented once in
`backend/src/services/`, and every screen reads the same answer.

| Rule | Meaning |
| --- | --- |
| **Live copy** | Not deleted and not sold. Only live copies count. |
| **Pieces** | `Σ (copy quantity × set piece count)` |
| **A copy's value** | Latest collected market estimate for its condition (catalog lookup or price scan), else the set's retail price, times quantity. Existing API/manual appraisals take precedence. Unknown stays `—`, not €0.00. |
| **Paid** | Recorded purchase price (including an explicit `0`); for a gift, the set's RRP/retail price; if blank, RRP/retail price, times quantity. Unknown stays `—` when neither exists. |
| **Collection worth** | Live kit copies. |

Selling a copy removes it from worth but keeps its row, so the ledger of what
changed hands survives. Deleting a kit hides it and its copies without
destroying the history.

## Set details from the catalog

Adding a set is a short wizard: enter the set number and fetch it — **no account
or API key required**.

1. In **Add kit**, type `10305` in the set number field.
2. Press **Fetch details**. It fills name, theme, year, pieces, minifigs and
   retail price, shows current New/Used market value, and saves the box picture.
   Choose **Use these details** to review step 2.
3. Step 2 shows the set details. Optionally tick **Add a copy now** to expand
   copy fields. If Fetch details finds nothing, **Enter details manually**
   unlocks the fact fields. Saving a new kit also runs a single-set price
   refresh; a price failure never stops the save.

Everything learned is cached permanently in your database, including image
bytes: a looked-up set opens instantly and works offline. If the Brickset API is
rate-limited or has no RRP, the public Brickset page fills the missing retail
price. Click any set picture to open the lightbox; click the image/backdrop,
press Escape, or use the close button to dismiss it.

Existing kits can be refreshed with **Collection → Actions → Update existing
entries**. It updates set facts and missing retail prices while preserving any
retail price or notes you entered.

What it deliberately does not do:

- **It never touches money you entered.** Your retail price and notes are
  yours; catalog RRP only fills an empty price field. Catalog market figures
  become a copy's **Worth now** for sealed/opened boxes, and the newest snapshot
  wins. Copy forms do not ask for Worth now.
- **It never blocks you.** If the catalog is down, rate-limiting or has no
  record of the set, Fetch details recovers nothing and unlocks manual entry.
- **It does not require an account.** Optional `BRICKSET_API_KEY` /
  `BRICKSET_API_KEYS` and `REBRICKABLE_API_KEY` prefer the official APIs; unset
  keys keep the public Brickset fallback.

Where the numbers come from, how the cache works and failure codes:
[`docs/OPS.MD`](docs/OPS.MD). Design: [`docs/ARCH.MD`](docs/ARCH.MD).

## Importing a list

A haul, wish list or spreadsheet column is one paste. **Import sets** on the
Collection screen accepts set numbers separated by commas, semicolons, spaces
or newlines.

1. Paste `10305, 75192, 10276`.
2. Catalog details load automatically before import; each row shows the found
   set's picture, name, pieces and retail price, or **Not in the catalog**.
3. Press **Import N sets**. Saving reuses fetched facts and adds **one copy**
   per set in the chosen condition (Sealed by default), or choose **No copies**
   to catalogue kits without a box. No purchase price is recorded, so Paid
   defaults to RRP until you enter it; worth comes from the latest market
   estimate (else retail) and later scans.

Every row reports **Added**, **Already yours**, **Not in the catalog**, or a
failure with its own **Retry**. Repeats, already-owned sets and invalid numbers
are skipped before any lookup. Fifty sets per paste; lookups and saves run
sequentially.

## Current prices

The **Dashboard** includes a **Current prices** panel answering "what would this
collection fetch today?". Its columns use the same totals as **Collection
worth** and **Spent on kits**: **sealed today** (unopened) and **opened today**
(used, complete). Each box counts at its latest market estimate for its
condition, else retail. Each column shows boxes covered, **Paid** (recorded
purchase price else RRP), and signed gain/percentage against Paid. Sealed +
opened reconciles with Collection worth, and their gains add to Collection worth
minus Spent on kits.

**Keyed price APIs are preferred; public pages are fallbacks.**

- With `BRICKOWL_API_KEY`, the official BrickOwl API supplies market estimates;
  Brickset's public page is not queried while BrickOwl answers. Without the key,
  available public sources are averaged and the launch price is never averaged —
  the first source with one wins. Disagreeing source figures are kept in the
  price cache.
- With `BRICKSET_API_KEY`, the Brickset API supplies the launch RRP and the
  public Brickset price source is disabled; it has no current New/Used values.
  Brickset's public page rate-limits aggressively (HTTP 429), so it is only a
  fallback when a keyed provider has no figure.
- BrickOwl's public page 403s a plain HTTP client (WAF bot wall); use
  `BRICKOWL_API_KEY` for current market prices.
- With all four BrickLink OAuth credentials, the official sold price guide adds
  New/Used EUR averages; the public BrickLink page is never scraped for prices.
  Refusals are reported, so a one-source mean cannot look like a two-source one.

**Opening the Dashboard costs nothing.** Tiles are computed on the server from
the collection totals and price cache — instant and offline. **Update prices**
is the explicit action that spends requests: it walks every set with up to 12
concurrent lookups while each source paces itself. While running, the Dashboard
shows live progress, completed/total sets, sets in flight, APIs queried and
refreshed/no-price/failed counts. The final report names sets it could not read
and sources that refused; a failure does not stop the run. Worth and price tiles
refresh when the scan completes.

A set with no cached quote is counted in "needs a fresh quote", never priced at
€0. Quotes older than 30 days are stale and flagged for rescan; the last quote
remains in use until a newer one replaces it.

Each set page (`/kit/:id`) shows its **3-day median** sealed and opened prices,
condition sources, retained price history newest first with each source's figure
on its own line, and an **Actions** menu with **Refresh prices** and **Refresh
set details**.

Market figures are a **snapshot**, not a live quote. `docs/OPS.MD` covers sources,
capabilities and failure codes.

## Export to Excel

**Actions → Export to Excel** on the Collection page downloads the whole
collection as one `.xlsx` workbook built by the backend.

| Sheet | Contents |
| --- | --- |
| **Summary** | Dashboard totals: pieces, worth, spent, sold |
| **Sets** | Every listed set with pieces, RRP, boxes owned and worth |
| **Copies** | Every box: condition, paid, value, storage, sold rows flagged |

Money is written as real numbers so you can sum columns. Totals are values, not
formulas, so they cannot drift from the app. Sold copies are included (dimmed and
marked `Sold`) but excluded from worth, matching the dashboard.

## Documentation

- [Architecture](docs/ARCH.MD) — Mermaid views, data model and design decisions
- [Operations](docs/OPS.MD) — deploy, TLS, backups, environment, dependency updates
- [Prices in pictures](docs/PRICES.md) — screenshots of the price estimator
- [Security](docs/SECURITY.MD) — sessions, ownership, throttling, secrets
- [Changelog](CHANGELOG.md) — features, changes and fixes
- [Agent guide](AGENTS.md) — layout and conventions
