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

Piece counts and set names can come from the [BrickLink](https://www.bricklink.com)
catalog instead of being typed — optional, and unset by default. See
[set details from BrickLink](#set-details-from-bricklink).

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

## Set details from BrickLink

Adding a set means typing its piece count, minifig count, year and theme. If you
have a BrickLink API key, the app looks those up instead:

```bash
# dev.env or prd.env — all four, or none
BRICKLINK_CONSUMER_KEY=...
BRICKLINK_CONSUMER_SECRET=...
BRICKLINK_TOKEN_VALUE=...
BRICKLINK_TOKEN_SECRET=...
```

With them set, the kit form shows **Fetch from BrickLink**: enter `10305`, and it
fills the name, theme, pieces, minifigs, year and a parts breakdown you can
review before applying. Get the keys from
[BrickLink's API registration](https://www.bricklink.com/v2/api/register_consumer.page).

What it does not do:

- **It never touches money.** Retail price and notes stay yours, and importing
  never overwrites them.
- **It never blocks you.** Without credentials the button is hidden and every
  field is manual; if BrickLink is down, you get an error and keep typing.
- **It spends requests carefully.** Answers are cached for 30 days, so a repeat
  lookup costs nothing — BrickLink rate-limits per day, and the UI says
  `(from cache)` when it did not call out.

Credential setup, rate limits and error codes: [`docs/OPS.MD`](docs/OPS.MD).
Design: [`docs/ARCH.MD`](docs/ARCH.MD).

## Documentation

- [Architecture](docs/ARCH.MD) — the data model and why it is split this way
- [Operations](docs/OPS.MD) — deploy, backups, environment
- [Security](docs/SECURITY.MD) — sessions, single-account instances, cookies
- [Agent guide](AGENTS.md) — layout and conventions
