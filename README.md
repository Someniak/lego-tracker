# LEGO Tracker

[![CI](https://github.com/Someniak/lego-tracker/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Someniak/lego-tracker/actions/workflows/ci.yml)
[![Diagrams](https://github.com/Someniak/lego-tracker/actions/workflows/diagrams.yml/badge.svg?branch=main)](https://github.com/Someniak/lego-tracker/actions/workflows/diagrams.yml)
[![Release image](https://github.com/Someniak/lego-tracker/actions/workflows/release.yml/badge.svg)](https://github.com/Someniak/lego-tracker/actions/workflows/release.yml)
[![Version](https://img.shields.io/badge/version-1.0.0-blue.svg)](CHANGELOG.md)

Track the LEGO kits you own, your pieces and what the collection is worth.
Rust (Axum + SQLite) backend, Svelte 5 SPA, shipped as a single container.

![LEGO Tracker dashboard showing collection worth, current prices and breakdowns](docs/screenshots/dashboard.png)

## The short version

- **Sets and boxes are separate** — enter each set once, then record every physical box with condition, quantity, price paid, value, location and sold history.
- **Keyless by default, optional APIs** — set details, prices and pictures work with no account or key; optional Brickset, Rebrickable, BrickOwl and BrickLink credentials improve the sources.
- **Cached locally forever** — catalog pages, price history and image bytes live in SQLite, so a looked-up set works offline and never re-asks a CDN for its picture.
- **Single-account and same-origin** — one collector, session cookies, no CORS, and write-only provider settings.
- **Docker everywhere** — hot-reload dev stack, or a Caddy TLS production stack pulled from GHCR.

## Run with Docker

The published image runs directly with a single command:

```bash
docker run -d --name lego-tracker \
  -p 8000:8000 \
  -e DATABASE_URL=sqlite:///data/lego.db \
  -e COOKIE_SECURE=false \
  -e BOOTSTRAP_EMAIL=you@example.com \
  -e BOOTSTRAP_PASSWORD='replace-with-a-long-random-password' \
  -v lego-tracker-data:/data \
  ghcr.io/someniak/lego-tracker:latest
```

Open <http://localhost:8000>. `COOKIE_SECURE=false` is for local HTTP only; for
a public host use the Caddy TLS stack in [Run in production](#run-in-production).

To build the image locally instead:

```bash
docker build -f docker/Dockerfile --target runtime -t lego-tracker:local .
docker run -d --name lego-tracker -p 8000:8000 \
  -e DATABASE_URL=sqlite:///data/lego.db \
  -e COOKIE_SECURE=false \
  -e BOOTSTRAP_EMAIL=you@example.com \
  -e BOOTSTRAP_PASSWORD='replace-with-a-long-random-password' \
  -v lego-tracker-data:/data \
  lego-tracker:local
```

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
For Kubernetes, use the Helm chart in [`charts/lego-tracker`](charts/lego-tracker)
and the guide in [`docs/KUBERNETES.MD`](docs/KUBERNETES.MD).

## Features

- **Collection tracking** — kits and physical copies with condition, quantity, paid price, value, storage and sold ledger; dashboard totals derive from the same rules as every screen. See [Architecture: the totals](docs/ARCH.MD#the-totals) and [data model](docs/ARCH.MD#the-data-model-and-why-it-is-split-this-way).
- **Catalog lookup** — keyless set facts, RRP, market snapshot and box pictures, with optional keyed APIs and permanent local caching. See [Operations: the catalog](docs/OPS.MD#the-catalog-optional-key-permanently-cached).
- **Bulk import** — paste up to 50 set numbers, preview catalog details, then import kits with one copy each or no copies. See [Operations: importing a list](docs/OPS.MD#importing-a-list).
- **Current prices** — keyed APIs preferred with public fallbacks, explicit price rescans with live progress, 3-day medians and retained price history. See [Current prices in pictures](docs/PRICES.md) and [Operations: the price table](docs/OPS.MD#the-price-table).
- **Excel export** — one `.xlsx` workbook with Summary, Sets and Copies sheets, numeric money and sold-copy ledger. See [Operations: export to Excel](docs/OPS.MD#export-to-excel).
- **Provider settings** — write-only in-app API keys, options and endpoint overrides that reload providers live. See [Operations: in-app provider settings](docs/OPS.MD#in-app-provider-settings).
- **Security** — single-account login, Argon2id, throttled sessions, owner-scoped data and same-origin headers. See [Security](docs/SECURITY.MD).

## Documentation

- [Architecture](docs/ARCH.MD) — Mermaid views, data model and design decisions
- [Operations](docs/OPS.MD) — deploy, TLS, backups, environment, dependency updates
- [Kubernetes](docs/KUBERNETES.MD) — Helm chart, Ingress/TLS, PVC and backups
- [Prices in pictures](docs/PRICES.md) — screenshots of the price estimator
- [Security](docs/SECURITY.MD) — sessions, ownership, throttling, secrets
- [Changelog](CHANGELOG.md) — features, changes and fixes
- [Agent guide](AGENTS.md) — layout and conventions
