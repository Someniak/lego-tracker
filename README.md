# LEGO Tracker

Track the LEGO kits you own, your overall piece count, and what the collection
is worth.

Each set is entered once with its own facts (piece count, retail price), then
every physical box you own of it is recorded separately — what you paid, what
it's worth now, where it lives, and whether it's sealed, complete, built or
incomplete. Duplicates collapse into one row with a quantity. Every total on the
dashboard is derived from those rows, so the collection stays consistent with
itself.

Rust (Axum + SQLite) backend, Svelte 5 SPA, shipped as a single container.

Set details, prices and pictures work **with no account or API key** — enter
`10305` and the form fills itself. Optional `BRICKSET_API_KEY` /
`BRICKSET_API_KEYS` (comma-separated key pool) and `REBRICKABLE_API_KEY` make
catalog lookups use those official APIs (Brickset
first, then Rebrickable), with the public Brickset page still available as
fallback; an optional `BRICKOWL_API_KEY` makes BrickOwl prices use its official
API. Optional BrickLink API OAuth credentials add its official price guide for
New/Used values. See
[set details from the catalog](#set-details-from-the-catalog) and
[current prices](#current-prices).

## Run in dev

Everything runs in Docker — no host Rust/Node. Ports are published and source
changes hot-reload.

```bash
make dev          # build + start, then watch source for changes
```

| Service                                     | URL                   |
| ------------------------------------------- | --------------------- |
| App (Vite, proxies `/api` to the backend) | http://localhost:8000 |
| API                                         | http://localhost:8080 |

The database auto-creates and auto-migrates on boot, and seeds one account:
`collector@lego.local` / `bricks-bricks`.

API keys and fixture overrides are optional. Copy `dev.env.example` to the
gitignored `dev.env`; `make dev`, `make dev-up` and `make run-backend` load it
automatically, and the keyless public fallbacks are used when it is absent. Every
provider option and credential is optional and can also be managed in the app
under **Settings**, including the public-price toggle/gap, BrickOwl country and
optional endpoint overrides: saved keys are write-only (the app shows only
whether a key is saved or coming from the environment, never the value), and
saving reloads the providers without a restart. A value saved in Settings
overrides the matching environment variable; removing it falls back to the
environment.

```bash
make dev-up    # start detached + watch      make dev-down   # stop
make dev-logs  # tail logs                   make shell      # shell in backend
make test      # backend + frontend suites
```

Run `make` for the full task list.

## Run in production

```bash
cp prd.env.example prd.env    # set BOOTSTRAP_PASSWORD, WEB_PORT and TLS settings
make prod-up                  # pull the GitHub-hosted image + Caddy and start
```

Production runs the app behind a Caddy TLS reverse proxy; `WEB_PORT` (default
5001) publishes HTTPS and the app port is not exposed directly. Caddy uses an
explicit certificate, public ACME, or a local self-signed CA fallback with a
persistent trusted root (see [`docs/OPS.MD`](docs/OPS.MD#tls-certificates)).
Version tags are built and published to GHCR by GitHub Actions; `IMAGE_TAG`
pins a release.

`npm run build` output is baked into the image and served by the Rust binary —
same origin, so session cookies work with no CORS. Deploy, TLS, backup and host
setup: [`docs/OPS.MD`](docs/OPS.MD).

## How the totals work

These rules are the whole app. They are implemented once, in
`backend/src/services/`, and every screen reads the same answer.

| Rule                       | Meaning                                                                                     |
| -------------------------- | ------------------------------------------------------------------------------------------- |
| **Live copy**        | Not deleted and not sold. Only live copies count.                                           |
| **Pieces**           | `Σ (copy quantity × set piece count)`                                                |
| **A copy's value**   | The latest collected market estimate for its condition (catalog lookup or price scan); otherwise the set's retail price — times quantity. Existing API/manual appraisals still take precedence. Unknown stays `—`, not €0.00. |
| **Paid**             | The copy's recorded purchase price (including an explicit `0`); for a gift, the set's RRP/retail price; if left blank, the set's RRP/retail price — times quantity. Unknown stays `—` when neither exists. |
| **Collection worth** | Live kit copies                                                                      |

Selling a copy removes it from the worth but keeps its row, so the ledger of
what changed hands survives. Deleting a kit hides it and everything under it
without destroying the history.

## Set details from the catalog

Adding a set is a short wizard: just enter the set number and fetch it from the
catalog — **no account or API key required**:

1. In **Add kit**, type `10305` in the set number field.
2. Press **Fetch details**. It fills the name, theme, year, pieces, minifigs and
   retail price, shows the current market value (new and used), and **saves the
   box picture**. Choose **Use these details** to review them in step 2.
3. Step 2 shows the set details. Optionally tick **Add a copy now** there to
   expand the copy fields (condition, quantity, price). If Fetch details finds
   nothing, **Enter details manually** unlocks those fields for hand entry.
   Saving a new kit automatically runs a single-set price refresh, so its
   market values appear without a separate **Update prices** step; a price
   failure never stops the kit from being saved.

Everything it learns is cached in your own database **permanently**, including the
image bytes. So a set you have looked up once opens instantly forever, works with
no internet, and never asks a third party for that picture again. Click any set
picture to expand it full-screen; click the image or backdrop, press Escape, or
use the close button to dismiss it. If the Brickset API is rate-limited or has no
RRP for a set, the public Brickset page fills the missing retail price. Existing
kits can be refreshed from catalog data with **Collection → Actions → Update
existing entries**; it updates set facts and missing retail prices while
preserving any retail price or notes you entered.

What it deliberately does not do:

- **It never touches money you entered.** Your retail price and notes are yours;
  the catalog's RRP only fills an empty price field. Its New and Used market
  figures become the copy's **Worth now** automatically for sealed and opened
  boxes, and the newest collected snapshot — catalog or price rescan — wins.
  Copy forms do not ask for Worth now.
- **It never blocks you.** If the catalog is down, rate-limiting or has no
  record of the set, Fetch details recovers nothing and unlocks the set-fact
  fields so the form still works by hand.
- **It does not require an account.** No sign-up, no seller registration, no
  key. Optional `BRICKSET_API_KEY` / `REBRICKABLE_API_KEY` make catalog lookups
  use those official APIs; unset keys keep the public Brickset fallback.

Where the numbers come from, how the cache works and the failure codes:
[`docs/OPS.MD`](docs/OPS.MD). Design: [`docs/ARCH.MD`](docs/ARCH.MD).

## Importing a list

A haul, a wish list, or a column copied out of a spreadsheet is one paste.
**Import sets** on the Collection screen takes a list of set numbers — commas,
semicolons, spaces or newlines, whatever the list arrives in:

1. Paste `10305, 75192, 10276`.
2. Each number's catalog details load automatically before you import; rows show
   the found set's picture, name, pieces and retail price, or **Not in the
   catalog**.
3. Press **Import N sets**. Saving reuses the fetched catalog facts, adding
   **one copy** per set in the chosen condition (Sealed by default) — or choose
   **No copies** to catalogue the kits without owning a box. No purchase price
   is recorded, so Paid defaults to the set's RRP until you enter what you paid;
   worth comes from the latest collected market estimate (else retail) and later
   price scans.

Every row says what happened to it — **Added**, **Already yours**, **Not in the
catalog**, or a failure with its own **Retry**. Repeats, numbers you already own
and anything that cannot be a set number are listed as skipped before any lookup
is spent. Fifty sets per paste; lookups and saves run sequentially.

## Current prices

The **Dashboard** includes a **Current prices** panel that answers "what would
this collection fetch today?". Its columns are built from the same totals as
**Collection worth** and **Spent on kits**, so the numbers always reconcile:
**sealed today** (unopened boxes) and **opened today** (used, complete boxes).
Each box counts at its latest collected market estimate for its condition,
else the set's retail price. Each column shows the
boxes it covers, **Paid** (recorded purchase price, else the set's RRP), and the
signed gain and percentage against Paid. Adding the two columns gives Collection
worth, and their gains add up to Collection worth minus Spent on kits; the
combined value is shown once in the top stat strip, not repeated in the price
panel.

**Keyed price APIs are preferred; public pages are fallbacks.** With
`BRICKOWL_API_KEY` set, the official BrickOwl API is asked for each set and
supplies the market estimate directly — Brickset's public page is not queried
while BrickOwl answers. Brickset (and BrickOwl's own public page when no key is
set) are keyless fallbacks for sets the keyed provider cannot price. Without
`BRICKOWL_API_KEY`, every available public source is asked and the shown figure
is the mean of what they say. Where two sources disagree, both numbers are kept
in the price cache. The launch price is never averaged: it is a fact, so the
first source with one wins.

Brickset's public page rate-limits aggressively (HTTP 429), which is why it is
only a fallback when a keyed provider has no figure. With `BRICKSET_API_KEY`
set, the Brickset API supplies the launch RRP for price rows and the public
Brickset price source is disabled; it does not carry current New/Used market
values. BrickOwl's public page answers `curl` but 403s a plain HTTP client — a
WAF bot wall; `BRICKOWL_API_KEY` uses its official API for current market
prices. With all four BrickLink API OAuth credentials set, the official
BrickLink sold price guide adds New/Used EUR averages too; its public page is
never scraped for prices. Any refusal is reported rather than hidden, so a
one-source mean cannot be mistaken for a two-source one.

**Opening the Dashboard costs nothing.** The tiles are computed on the server
with the rest of the collection totals, and the section only reads the price
cache to know which sets need a fresh quote — instant and offline. **Update
prices** on the Dashboard is the explicit action that spends requests: it walks
every set in the collection with up to 12 concurrent lookups while each price
source still paces its own requests, so different APIs and network waits overlap
without bursting one host. While it runs the Dashboard shows a live progress bar,
completed/total sets, the sets in flight, the APIs being queried and
refreshed/no-price/failed counts; when it finishes it reports how many now have a
price, how many were read without one, and names any set it could not read and
any source that refused — a failure does not stop the run. Collection worth and
the price tiles refresh when the scan completes.

A set with no cached quote is counted in the "needs a fresh quote" notice rather
than silently priced at €0. Quotations older than 30 days are treated as stale
and flagged for a rescan; the last quote a source gave remains in use until a
newer one replaces it.

Each set's own page (`/kit/:id`) shows its **3-day median** sealed and opened
market prices (one latest-known close per day inside the window), each
condition's source(s), the retained price history newest first with every
source's own figure on its own line, and an **Actions** menu with **Refresh
prices** and **Refresh set details** for that set.

The market figures are a **snapshot**, not a live quote. `docs/OPS.MD` covers
where they come from, what each source can and cannot supply, and the failure
codes.

## Export to Excel

**Actions → Export to Excel** on the Collection page downloads your whole
collection as
one `.xlsx` workbook — no plugin needed, it is built by the backend. Three sheets:

| Sheet                 | What is in it                                                          |
| --------------------- | ---------------------------------------------------------------------- |
| **Summary**     | The dashboard totals: pieces, worth, spent, sold                       |
| **Sets**        | Every set you listed, with pieces, RRP, boxes owned and worth          |
| **Copies**      | Every box: condition, what you paid, value, storage, sold rows flagged |

Money arrives as real numbers, so you can sum a column. The totals are values
rather than formulas, which is why they cannot drift from the app. Sold copies are
included (dimmed and marked `Sold`) but excluded from the worth — the same rule
as the dashboard.

## Documentation

- [Architecture](docs/ARCH.MD) — the data model and why it is split this way
- [Operations](docs/OPS.MD) — deploy, backups, environment, dependency updates
- [Prices in pictures](docs/PRICES.md) — screenshots of the price estimator, with what each figure is made of
- [Security](docs/SECURITY.MD) — sessions, single-account instances, cookies
- [Changelog](CHANGELOG.md) — features, changes and fixes
- [Agent guide](AGENTS.md) — layout and conventions
