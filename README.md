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
`10305` and the form fills itself. Optional Rebrickable and Brickset API keys
are preferred for set-fact lookups when set, with the public fallback still
available. See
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

```bash
make dev-up    # start detached + watch      make dev-down   # stop
make dev-logs  # tail logs                   make shell      # shell in backend
make test      # backend + frontend suites
```

Run `make` for the full task list.

## Run in production

```bash
cp prd.env.example prd.env    # set BOOTSTRAP_PASSWORD, WEB_PORT…
make prod-up                  # build :dev locally, run the pull-only prod stack
```

`npm run build` output is baked into the image and served by the Rust binary —
same origin, so session cookies work with no CORS. Deploy, backup and host
setup: [`docs/OPS.MD`](docs/OPS.MD).

## How the totals work

These rules are the whole app. They are implemented once, in
`backend/src/services/`, and every screen reads the same answer.

| Rule                       | Meaning                                                                                     |
| -------------------------- | ------------------------------------------------------------------------------------------- |
| **Live copy**        | Not deleted and not sold. Only live copies count.                                           |
| **Pieces**           | `Σ (copy quantity × set piece count)`                                                |
| **A copy's value**   | What you appraised it at; otherwise the latest collected market estimate for its condition; otherwise the set's retail price — times quantity. Unknown stays `—`, not €0.00. |
| **Paid**             | The copy's recorded purchase price (including an explicit `0`); if left blank, the set's RRP/retail price — times quantity. Unknown stays `—` when neither exists. |
| **Collection worth** | Live kit copies                                                                      |

Selling a copy removes it from the worth but keeps its row, so the ledger of
what changed hands survives. Deleting a kit hides it and everything under it
without destroying the history.

## Set details from the catalog

Adding a set means typing its name, piece count, minifigs, year, theme and price.
The app looks those up instead — **no account or API key required**:

1. Type `10305` in the set number field.
2. Press **Fetch details**.
3. It fills the name, theme, year, pieces, minifigs and RRP, shows the current
   market value (new and used), and **saves the box picture**.

Everything it learns is cached in your own database **permanently**, including the
image bytes. So a set you have looked up once opens instantly forever, works with
no internet, and never asks a third party for that picture again.

What it deliberately does not do:

- **It never touches money you entered.** Your retail price, appraised value and
  notes are yours; the catalog's RRP only fills an empty price field. Its New and
  Used market figures become the **Worth now** fallback for sealed and opened
  copies until you override them, and the newest collected snapshot — catalog or
  price rescan — wins.
- **It never blocks you.** If the catalog is down or rate-limiting, the form still
  works by hand.
- **It does not require an account.** No sign-up, no seller registration, no
  key. Optional `REBRICKABLE_API_KEY` / `BRICKSET_API_KEY` values make catalog
  lookups use the official APIs; unset keys keep the public fallback.

Where the numbers come from, how the cache works and the failure codes:
[`docs/OPS.MD`](docs/OPS.MD). Design: [`docs/ARCH.MD`](docs/ARCH.MD).

## Importing a list

A haul, a wish list, or a column copied out of a spreadsheet is one paste.
**Import sets** on the Collection screen takes a list of set numbers — commas,
semicolons, spaces or newlines, whatever the list arrives in:

1. Paste `10305, 75192, 10276`.
2. Press **Import 3 sets**.
3. Each number is looked up once, then becomes a kit with **one copy** in the
   condition you pick. No purchase price is recorded, so Paid defaults to the
   set's RRP until you enter what you paid; the copy's worth uses the latest
   collected market estimate for that condition (else the set's retail price)
   until you appraise it.

Every row says what happened to it — **Added**, **Already yours**, **Not in the
catalog**, or a failure with its own **Retry**. Repeats, numbers you already own
and anything that cannot be a set number are listed before you start and skipped
without spending a lookup. Fifty sets per paste; the catalog is asked once per
set, one after another.

## Current prices

The **Current prices** popup (Collection → **Actions** → **View current prices**)
answers "what would this collection fetch today?" as a compact summary. The
latest per-set New/Used figures live on the Collection list and drive each copy’s
**Worth now**; the popup rolls them into three headlines: **sealed today**
(unopened boxes), **opened today** (used, complete boxes), and **sealed + opened**.
Each total multiplies by the boxes you actually own and carries its signed change
since launch as an amount and a percentage against what the same boxes cost at
introduction. The popup also shows estimate coverage, the oldest quote date and
the update status.

**Every public source is asked, and the price is the mean of what they say.**
Brickset publishes both figures for nearly every set; **BrickOwl** adds its own
sealed and complete lots; **BrickLink** is asked last. All three are public web
pages — no account, no API key, no OAuth — so this works on a fresh install with
nothing configured. Where two sources disagree, both numbers are kept and the
popup says whose figures went into the mean. The launch price is never averaged:
it is a fact, so the first source with one wins.

In practice Brickset answers and the other two are silent: BrickLink serves its
prices by authenticated AJAX (the page has no price in it), and BrickOwl answers
`curl` but 403s a plain HTTP client — a WAF bot wall. That is reported rather than
hidden, so a one-source mean cannot be mistaken for a three-source one.

**Opening the popup costs nothing.** It is answered entirely from the price cache
in your own database, so it is instant and works offline. **Update prices** (in
the popup or Collection → **Actions**) is the explicit action that spends
requests: it walks every set in the collection, spaced 400 ms apart and 250 ms
between sources so they are not hammered. While it runs the popup shows a live
progress bar, completed/total sets, the current set and refreshed/no-price/failed
counts; when it finishes it reports how many now have a price, how many were read
without one, and names any set it could not read and any source that refused — a
failure does not stop the run. Collection worth refreshes when the scan completes.

A set nobody has looked up reads as "no price" rather than €0, and the popup
says how many sets the estimate actually covers. Quotations older than 30 days
are treated as stale — the last quote a source gave is better than nothing, and
the coverage line keeps that age visible.

The market figures are a **snapshot**, not a live quote. `docs/OPS.MD` covers
where they come from, what each source can and cannot supply, and the failure
codes.

## Export to Excel

The **Export to Excel** button on the dashboard downloads your whole collection as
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
