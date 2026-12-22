# LEGO Tracker — agent guide

Track the LEGO kits you own, your pieces, and what the collection is worth.
Rust (Axum + SQLite) backend, Svelte 5 SPA, shipped as a single container.
Human overview: [`README.md`](README.md).

## Layout

| Path | What lives there |
| --- | --- |
| `backend/` | Rust crate — `src/` (see [`backend/AGENTS.md`](backend/AGENTS.md)), `migrations/` (plain SQL, embedded), `tests/` (HTTP integration tests) |
| `frontend/` | Svelte 5 SPA — see [`frontend/AGENTS.md`](frontend/AGENTS.md) |
| `docker/` | `Dockerfile` + Compose (dev / build / prod) + Caddy TLS proxy config |
| `docs/` | [`ARCH.MD`](docs/ARCH.MD), OPS, SECURITY |
| `.agents/skills/` | Reusable Agent Skills |

## Run (everything is Docker — no host Rust/Node)

- `make dev` (foreground) or `make dev-up` (detached) — build + hot-reload stack; `make dev-down` stops it.
- App <http://localhost:8000> · API <http://localhost:8080>.
- The database auto-creates and auto-migrates, and seeds `collector@lego.local` / `bricks-bricks`.
- `make` with no arguments lists every target.

## Checks (these are the gate — all must pass)

- `make test-backend` — `cargo test --locked`: unit tests plus the HTTP integration suite in `backend/tests/`.
- `make test-frontend` — `npm run check` (**0 errors, 0 warnings**) then `npm run test:unit`.
- `make lint` — `cargo fmt --check` then `cargo clippy --all-targets --locked -- -D warnings`. Warnings are errors here; do not add `#[allow]` to silence one, fix the cause.

## Conventions

- **Backend** — handlers in `src/api/` stay thin: parse, call one function in `src/services/`, return a type from `src/models.rs`. Every rule that is not "the client sent nonsense" belongs in `services/`.
- **Ownership** — every collection query is scoped by `owner_id`, which comes from the session via the `CurrentUser` extractor. Never accept an owner id from the request body or a query parameter.
- **Money** — integer cents, end to end. Parse and format only at the edge (`frontend/src/lib/format.ts`). A float anywhere in the middle loses cents.
- **Deleting** — soft delete only (`is_deleted`). Nothing cascades; deleted kits and copies are hidden from reads, totals, exports and the sold ledger, while their rows remain in the database so the history is not destroyed.
- **Optional integrations degrade, they never block.** The catalog works keyless, so a fresh install has it. Optional `BRICKSET_API_KEY` / `BRICKSET_API_KEYS` (keys combined into one pool) and `REBRICKABLE_API_KEY` are preferred for set facts (Brickset API first, then Rebrickable API), with the public Brickset page as fallback; Brickset API keys also supply the launch RRP for price rows and replace the public Brickset price fallback. An optional `BRICKOWL_API_KEY` makes BrickOwl prices use its API and skips the public price pages while it has a market figure. Optional BrickLink API OAuth credentials (`BRICKLINK_CONSUMER_KEY`, `BRICKLINK_CONSUMER_SECRET`, `BRICKLINK_TOKEN_VALUE`, `BRICKLINK_TOKEN_SECRET`) add BrickLink's official sold price guide for New/Used; the public BrickLink page stays image-CDN only. The same provider credentials/options can be saved in-app via **Settings** (`app_settings`, migration `0015`), which override the environment values and reload providers live; app-saved secrets are write-only — never return, echo, log or prefill a saved secret value (GET returns only configured/source status). Never make a third party a boot requirement, and never make a feature depend on an account the user must create.
- **Migrations** — append a new file to `backend/migrations/`; never edit one that has shipped. They are embedded in the binary and run on boot.
- **Frontend** — never use native `confirm()` / `alert()` / `prompt()`: use `ConfirmModal` and `flash`. Copy is literal English (the app is English-only); do not add an i18n layer nobody asked for.
- **Dependencies** — Renovate (`renovate.json`) proposes every bump; nothing is automerged, so every bump is reviewed and merged by hand after CI passes. Do not hand-edit a version that Renovate manages, and do not merge a dependency PR without a green CI run (or running `make test` and `make lint` locally). Actions stay pinned to full SHAs. See [`docs/OPS.MD`](docs/OPS.MD#dependency-updates-renovate).
- **Docs stay current** — [`docs/ARCH.MD`](docs/ARCH.MD) is the doc most prone to drift. On any change that touches behaviour, data or UI, update it **and re-check it against the implementation** — don't assume it still matches.
