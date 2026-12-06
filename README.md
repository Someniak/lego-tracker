# LEGO Tracker

Track the LEGO kits you own, your overall piece count, and what the collection
is worth.

Each set is entered once with its own facts (piece count, retail price), then
every physical box you own of it is recorded separately — what you paid, what
it's worth now, where it lives, and whether it's sealed, complete, built or
incomplete. Duplicates collapse into one row with a quantity. Bulk loose pieces
are tracked the same way. Every total on the dashboard is derived from those
rows, so the collection stays consistent with itself.

Rust (Axum + SQLite) backend, Svelte 5 SPA, shipped as a single container.

Set details, prices and pictures come from the LEGO catalog **with no account or
API key** — enter `10305` and the form fills itself. See
[set details from the catalog](#set-details-from-the-catalog).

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

These four rules are the whole app. They are implemented once, in
`backend/src/services/`, and every screen reads the same answer.

| Rule | Meaning |
| --- | --- |
| **Live copy** | Not deleted and not sold. Only live copies count. |
| **Pieces** | `Σ (copy quantity × set piece count)` + `Σ loose part quantity` |
| **A copy's value** | The value you appraised it at, or the set's retail price if you never did — times quantity |
| **Collection worth** | Live kit copies + loose parts |

Selling a copy removes it from the worth but keeps its row, so the ledger of
what changed hands survives. Deleting a kit hides it and everything under it
without destroying the history.

## Set details from the catalog

Adding a set means typing its name, piece count, minifigs, year, theme and price.
The app looks those up instead — **no account, no API key, nothing to configure**:

1. Type `10305` in the set number field.
2. Press **Fetch details**.
3. It fills the name, theme, year, pieces, minifigs and RRP, shows the current
   market value (new and used), and **saves the box picture**.

Everything it learns is cached in your own database **permanently**, including the
image bytes. So a set you have looked up once opens instantly forever, works with
no internet, and never asks a third party for that picture again.

What it deliberately does not do:

- **It never touches money you entered.** Your retail price and notes are yours;
  the catalog's RRP only fills an empty price field.
- **It never blocks you.** If the catalog is down or rate-limiting, the form still
  works by hand.
- **It does not ask for an account.** No sign-up, no seller registration, no key.

Where the numbers come from, how the cache works and the failure codes:
[`docs/OPS.MD`](docs/OPS.MD). Design: [`docs/ARCH.MD`](docs/ARCH.MD).

## Export to Excel

The **Export to Excel** button on the dashboard downloads your whole collection as
one `.xlsx` workbook — no plugin needed, it is built by the backend. Four sheets:

| Sheet | What is in it |
| --- | --- |
| **Summary** | The dashboard totals: pieces, worth, spent, sold |
| **Sets** | Every set you listed, with pieces, RRP, boxes owned and worth |
| **Copies** | Every box: condition, what you paid, value, storage, sold rows flagged |
| **Loose parts** | Part number, colour, category, quantity and value |

Money arrives as real numbers, so you can sum a column. The totals are values
rather than formulas, which is why they cannot drift from the app. Sold copies are
included (dimmed and marked `Sold`) but excluded from the worth — the same rule
as the dashboard.

## Documentation

- [Architecture](docs/ARCH.MD) — the data model and why it is split this way
- [Operations](docs/OPS.MD) — deploy, backups, environment, dependency updates
- [Security](docs/SECURITY.MD) — sessions, single-account instances, cookies
- [Agent guide](AGENTS.md) — layout and conventions
