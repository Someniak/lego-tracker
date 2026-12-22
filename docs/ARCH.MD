# Architecture

LEGO Tracker is a **modular monolith**: one Rust/Axum binary serves both the JSON
API and the built Svelte 5 SPA from the same origin, with SQLite (WAL) as the
only datastore. There is no CORS surface and no separate frontend server in
production. A Caddy reverse proxy is the public TLS edge; the `web` container is
internal-only.

## Architecture views

Diagram sources live under [`docs/arch/architecture/`](arch/architecture/) and
[`docs/arch/flows/`](arch/flows/); rendered SVGs live in
[`docs/arch/exports/`](arch/exports/). Regenerate them with `make diagrams`;
`make diagrams-check` (and CI) fails when an SVG is stale.

### System context

```mermaid
flowchart LR
    Collector([Collector])

    subgraph Owned["Lego Tracker (self-hosted)"]
        System["Lego Tracker<br/>Rust API + Svelte SPA"]
    end

    subgraph External["External / third-party (public internet)"]
        Brickset["Brickset API and public page<br/>(Brickset)"]
        Rebrickable["Rebrickable API and CDN<br/>(Rebrickable)"]
        BrickOwl["BrickOwl API and public page<br/>(BrickOwl)"]
        BrickLink["BrickLink API and image CDN<br/>(BrickLink)"]
    end

    Collector -->|"HTTPS (public)"| System
    System -->|"HTTPS outbound, optional key"| Brickset
    System -->|"HTTPS outbound, optional key"| Rebrickable
    System -->|"HTTPS outbound, optional key"| BrickOwl
    System -->|"HTTPS outbound, optional OAuth"| BrickLink

    classDef actor fill:#fefce8,stroke:#ca8a04,color:#713f12
    classDef internal fill:#eff6ff,stroke:#2563eb,color:#1e3a8a
    classDef saas fill:#fef2f2,stroke:#dc2626,color:#7f1d1d
    class Collector actor
    class System internal
    class Brickset,Rebrickable,BrickOwl,BrickLink saas
```

Source: [`archi-system-context.mmd`](arch/architecture/archi-system-context.mmd) ·
SVG: [`archi-system-context.svg`](arch/exports/archi-system-context.svg).

### Application architecture

```mermaid
flowchart LR
    subgraph Client["Client — browser"]
        UI["Svelte 5 SPA"]
        APIClient["API client (fetch /api)"]
    end

    subgraph App["Internal — lego-tracker container"]
        Edge["Security middleware<br/>CSP · SameOrigin"]
        AuthN["Authentication<br/>CurrentUser extractor"]
        AuthZ["Authorization<br/>owner_id scoping"]
        API["HTTP handlers<br/>api/"]
        Services["Domain services<br/>kits · copies · catalog · pricing · settings"]
        Repos["Repositories<br/>SQL only"]
        Providers["Provider registry<br/>integrations/"]
        Images["Image cache<br/>5 MiB cap"]
    end

    subgraph Data["Owned infrastructure"]
        DB[(SQLite WAL<br/>/data/lego.db)]
    end

    subgraph External["External / third-party (outbound HTTPS)"]
        ProvidersExt["Catalog and price APIs<br/>public pages"]
        CDNs["Image CDNs"]
    end

    UI --> APIClient -->|"HTTPS same-origin"| Edge
    Edge --> AuthN --> AuthZ --> API --> Services --> Repos --> DB
    Services --> Providers -->|"HTTPS outbound"| ProvidersExt
    Services --> Images -->|"HTTPS outbound"| CDNs
    Images --> DB

    classDef internal fill:#eff6ff,stroke:#2563eb,color:#1e3a8a
    classDef infra fill:#f3f4f6,stroke:#6b7280,color:#374151
    classDef saas fill:#fef2f2,stroke:#dc2626,color:#7f1d1d
    class UI,APIClient,Edge,AuthN,AuthZ,API,Services,Repos,Providers,Images internal
    class DB infra
    class ProvidersExt,CDNs saas
```

Source: [`archi-application.mmd`](arch/architecture/archi-application.mmd) ·
SVG: [`archi-application.svg`](arch/exports/archi-application.svg).

### Runtime architecture

```mermaid
flowchart TB
    subgraph Web["web container — single replica"]
        Entry["lego-tracker binary"]
        subgraph Runtime["Tokio runtime (one process)"]
            HTTP["Axum HTTP server<br/>:8000"]
            Blocking["spawn_blocking pool<br/>Argon2 · ureq · xlsx"]
            Purge["Session purge task<br/>every 6 h, started once"]
            Rescan["Price rescan tasks<br/>one per owner (RescanGuard)"]
            State["In-memory state<br/>LoginLimiter · KeyedLocks · Registry · Sources"]
        end
    end

    DB[(SQLite WAL<br/>/data/lego.db)]

    Entry --> HTTP
    Entry --> Purge
    HTTP --> Blocking
    HTTP --> State
    HTTP --> Rescan
    HTTP --> DB
    Purge --> DB
    Rescan --> DB

    classDef internal fill:#eff6ff,stroke:#2563eb,color:#1e3a8a
    classDef infra fill:#f3f4f6,stroke:#6b7280,color:#374151
    class Entry,HTTP,Blocking,Purge,Rescan,State internal
    class DB infra
```

Source: [`archi-runtime.mmd`](arch/architecture/archi-runtime.mmd) ·
SVG: [`archi-runtime.svg`](arch/exports/archi-runtime.svg).

### Deployment architecture

```mermaid
flowchart TB
    Browser([Collector])

    subgraph Host["Deploy host — Docker Compose"]
        Caddy["Caddy edge<br/>HTTPS WEB_PORT:443"]
        subgraph Web["web container (internal only :8000)"]
            App["Lego Tracker<br/>Rust + SPA"]
        end
        subgraph Volumes["Named volumes"]
            DataVol[("lego-tracker-data<br/>/data")]
            CaddyVol[("caddy-data + caddy-config")]
        end
        Env["prd.env"]
    end

    subgraph GH["GitHub"]
        Actions["GitHub Actions<br/>release.yml"]
        GHCR["Container registry (GHCR)"]
    end

    subgraph Third["External / third-party"]
        Providers["Catalog/price APIs<br/>public pages and image CDNs"]
    end

    Browser -->|"HTTPS (public)"| Caddy
    Caddy -->|"HTTP internal"| App
    App -->|"SQL local"| DataVol
    Caddy --- CaddyVol
    Env -.-> App
    Actions -->|"push image"| GHCR
    GHCR -->|"docker pull"| Host
    App -->|"HTTPS outbound"| Providers

    classDef actor fill:#fefce8,stroke:#ca8a04,color:#713f12
    classDef internal fill:#eff6ff,stroke:#2563eb,color:#1e3a8a
    classDef infra fill:#f3f4f6,stroke:#6b7280,color:#374151
    classDef saas fill:#fef2f2,stroke:#dc2626,color:#7f1d1d
    class Browser actor
    class Caddy,App,Actions,GHCR internal
    class DataVol,CaddyVol,Env infra
    class Providers saas
```

Source: [`archi-deployment.mmd`](arch/architecture/archi-deployment.mmd) ·
SVG: [`archi-deployment.svg`](arch/exports/archi-deployment.svg).

### Delivery and CI/CD

```mermaid
flowchart LR
    Dev([Developer])

    subgraph GH["GitHub"]
        Repo["Repository<br/>main + feature branches"]
        CI["CI workflow<br/>lint · test · audit · build"]
        Release["Release workflow<br/>v* tags / workflow_dispatch"]
        Strix["Strix workflow<br/>weekly + manual"]
        Renovate["Renovate App<br/>dependency PRs"]
        CodeScan["GitHub Code Scanning"]
        GHCR["Container registry (GHCR)"]
    end

    Deploy["Deploy host<br/>make prod-up"]

    Dev -->|"push / PR"| Repo
    Repo --> CI
    Repo -->|"v* tag"| Release
    Repo -->|"schedule / manual"| Strix
    Renovate -->|"PRs"| Repo
    Release -->|"build docker/Dockerfile runtime"| GHCR
    GHCR -->|"pull image"| Deploy
    Strix -->|"filtered SARIF"| CodeScan

    classDef actor fill:#fefce8,stroke:#ca8a04,color:#713f12
    classDef internal fill:#eff6ff,stroke:#2563eb,color:#1e3a8a
    classDef saas fill:#fef2f2,stroke:#dc2626,color:#7f1d1d
    class Dev actor
    class Repo,CI,Release,Strix,CodeScan internal
    class Renovate,GHCR saas
    class Deploy internal
```

Source: [`archi-delivery.mmd`](arch/architecture/archi-delivery.mmd) ·
SVG: [`archi-delivery.svg`](arch/exports/archi-delivery.svg).

GitHub Actions is the orchestration origin; the runners are GitHub-hosted and
execute the workflow steps, not the deploy host. `.github/workflows/ci.yml`
runs `cargo fmt --check`, clippy with `-D warnings`, backend tests,
`rustsec/audit-check`, frontend `svelte-check`, Vitest and the production bundle
on every PR and push to `main`. `.github/workflows/diagrams.yml` checks that the
committed Mermaid SVGs are current on PRs and regenerates/commits them on
`main`. `.github/workflows/release.yml` builds `docker/Dockerfile` (`runtime`
target) and pushes `ghcr.io/someniak/lego-tracker` on `v*` tags or manual
dispatch; the deploy host pulls that image with `make prod-up`.
`.github/workflows/strix.yml` runs the optional scheduled/manual Strix scan and
uploads filtered SARIF to GitHub Code Scanning. Renovate runs as the hosted
GitHub App and opens dependency PRs; nothing is automerged.

### Observability

```mermaid
flowchart LR
    App["Lego Tracker (web)"]
    Logs["Container stdout/stderr<br/>json-file 10MB × 3"]
    Health["Docker healthcheck<br/>/api/healthz"]
    Probe["External uptime probe<br/>(inferred)"]
    Agg["Log aggregation<br/>(inferred)"]
    Alert["Alerting<br/>(inferred)"]
    Strix["Strix workflow"]
    Scan["GitHub Code Scanning"]

    App -->|"tracing logs"| Logs
    App -->|"GET /api/healthz"| Health
    Health --> Probe
    Logs -.-> Agg -.-> Alert
    Probe -.-> Alert
    Strix -->|"filtered SARIF"| Scan

    classDef internal fill:#eff6ff,stroke:#2563eb,color:#1e3a8a
    classDef infra fill:#f3f4f6,stroke:#6b7280,color:#374151
    classDef inferred fill:#fefce8,stroke:#ca8a04,color:#713f12
    class App,Strix,Scan internal
    class Logs,Health infra
    class Probe,Agg,Alert inferred
```

Source: [`archi-observability.mmd`](arch/architecture/archi-observability.mmd) ·
SVG: [`archi-observability.svg`](arch/exports/archi-observability.svg).

The app emits structured `tracing` logs to stdout/stderr (captured by Docker's
`json-file` driver with `max-size: 10m`, `max-file: 3`) and exposes
`GET /api/healthz` (200 `{"status":"ok"}` after `SELECT 1`, 503 otherwise).
There are **no metrics or trace endpoints** in the codebase; uptime probes, log
aggregation and alerting are documented operational integrations (`docs/OPS.MD`),
not bundled services.

### Operations and backup

```mermaid
flowchart LR
    Cron["cron / operator"]
    Backup["make server-backup"]
    Restore["make server-restore"]
    Drill["Restore drill<br/>scratch volume"]
    Snap["backups/lego-*.db<br/>mode 0600"]
    Offsite["Off-host copy<br/>(documented rsync/restic)"]
    DB[("SQLite volume")]

    Cron --> Backup -->|"sqlite3 .backup + compose cp"| Snap
    Snap -->|"encrypted copy"| Offsite
    Cron --> Restore
    Restore -->|"stop web, replace /data, start"| DB
    Drill -->|"verify PRAGMA integrity_check"| DB

    classDef internal fill:#eff6ff,stroke:#2563eb,color:#1e3a8a
    classDef infra fill:#f3f4f6,stroke:#6b7280,color:#374151
    classDef inferred fill:#fefce8,stroke:#ca8a04,color:#713f12
    class Cron,Backup,Restore,Drill internal
    class Snap,DB infra
    class Offsite inferred
```

Source: [`archi-operations.mmd`](arch/architecture/archi-operations.mmd) ·
SVG: [`archi-operations.svg`](arch/exports/archi-operations.svg).

### Data model

```mermaid
erDiagram
    USERS ||--o{ SESSIONS : owns
    USERS ||--o{ KITS : owns
    KITS ||--o{ COPIES : contains
    USERS ||--o{ COPIES : owns

    USERS {
      int id PK
      string email
      string name
      string password_hash
    }
    SESSIONS {
      string token_hash PK
      int user_id FK
      int expires_at
    }
    KITS {
      int id PK
      int owner_id FK
      string set_number
      string name
      int piece_count
      int retail_price_cents
      int market_new_cents
      int market_used_cents
      int is_deleted
    }
    COPIES {
      int id PK
      int kit_id FK
      int owner_id FK
      string condition
      int quantity
      int purchase_price_cents
      int value_cents
      string sold_at
      int is_deleted
    }
    APP_SETTINGS {
      string key PK
      string value
      string updated_at
    }
    CATALOG_CACHE {
      string cache_key PK
      string payload
      string fetched_at
    }
    PRICE_CACHE {
      string set_number PK
      string payload
      string fetched_at
    }
    PRICE_HISTORY {
      int id PK
      string set_number
      string payload
      string fetched_at
    }
    IMAGES {
      string image_key PK
      string kind
      string content_type
      blob bytes
      int byte_size
      int missing
    }
```

Source: [`archi-data-model.mmd`](arch/architecture/archi-data-model.mmd) ·
SVG: [`archi-data-model.svg`](arch/exports/archi-data-model.svg).

`APP_SETTINGS`, `CATALOG_CACHE`, `PRICE_CACHE`, `PRICE_HISTORY` and `IMAGES` are
keyed global tables (settings are provider configuration, caches are shared
catalog facts) rather than per-user rows; `kits` and `copies` are owner-scoped.
The `parts` tables were dropped in migration `0011`.

### Key runtime flows

```mermaid
flowchart LR
    Collector([Collector])

    subgraph Access["Account access"]
        Login["Login and session"]
        Password["Change password"]
    end

    subgraph CatalogPricing["Catalog and prices"]
        Catalog["Catalog lookup"]
        Rescan["Price rescan"]
    end

    Collector --> Login
    Collector --> Catalog
    Collector --> Rescan
    Login --> Password
    Login --> Catalog
    Rescan --> Catalog

    classDef actor fill:#fefce8,stroke:#ca8a04,color:#713f12
    classDef internal fill:#eff6ff,stroke:#2563eb,color:#1e3a8a
    class Collector actor
    class Login,Password,Catalog,Rescan internal
```

Source: [`flows-overview.mmd`](arch/flows/flows-overview.mmd) ·
SVG: [`flows-overview.svg`](arch/exports/flows-overview.svg).

#### Login and session

Actor: Collector. Trigger: submits credentials. Outcome: an HttpOnly
`SameSite=Lax` session cookie, or a throttled 401/429.

```mermaid
sequenceDiagram
    box rgb(254,252,232) Users
        actor Collector
    end
    box rgb(239,246,255) Internal — lego-tracker container
        participant UI as Svelte SPA
        participant API as Auth API
        participant Limiter as LoginLimiter
        participant KDF as spawn_blocking pool
        participant DB as SQLite
    end

    Collector->>UI: Enter email and password
    UI->>API: POST /api/auth/login
    API->>Limiter: begin(email)
    Limiter-->>API: reserved slot or 429
    API->>KDF: verify Argon2id off runtime
    KDF->>DB: read user password hash
    DB-->>KDF: hash
    alt credentials valid
        API->>Limiter: succeeded()
        API->>DB: insert session with sha256(token)
        API-->>UI: 200 + HttpOnly SameSite=Lax cookie
        UI-->>Collector: Collection screen
    else invalid
        API->>Limiter: failed()
        API-->>UI: 401 not_authenticated
    end

    Collector->>UI: Open collection
    UI->>API: GET /api/kits with session cookie
    API->>DB: lookup sha256(cookie), expires_at > now
    API-->>UI: owner-scoped JSON
```

Source: [`flows-auth-session.mmd`](arch/flows/flows-auth-session.mmd) ·
SVG: [`flows-auth-session.svg`](arch/exports/flows-auth-session.svg).

#### Catalog lookup

Actor: Collector. Trigger: enters a set number in Add kit. Outcome: cached set
facts, RRP and market snapshot prefilling the form, with the image cached in
SQLite.

```mermaid
sequenceDiagram
    box rgb(254,252,232) Users
        actor Collector
    end
    box rgb(239,246,255) Internal — lego-tracker container
        participant UI as Svelte SPA
        participant API as Catalog API
        participant Catalog as Catalog Service
        participant Cache as Catalog Cache
        participant Images as Image Cache
        participant DB as SQLite
    end
    box rgb(254,242,242) External / third-party
        participant Providers as Catalog providers
        participant CDN as Image CDN
    end

    Collector->>UI: Enter set number 10305
    UI->>API: GET /api/catalog/set/10305
    API->>Catalog: lookup(10305)
    Catalog->>Cache: read catalog:10305-1
    alt cache hit
        Cache-->>Catalog: SetPage + fetched_at
    else cache miss
        Catalog->>Providers: keyed API first, public page fallback
        Providers-->>Catalog: SetPage JSON or HTML
        Catalog->>Cache: store permanently
    end
    Catalog->>Images: get set image
    Images->>CDN: fetch raster image (max 5 MiB)
    CDN-->>Images: image bytes
    Images->>DB: store bytes or cached miss
    Catalog-->>API: ImportedKit
    API-->>UI: facts + market snapshot + image URL
    UI-->>Collector: Prefill kit form
```

Source: [`flows-catalog-lookup.mmd`](arch/flows/flows-catalog-lookup.mmd) ·
SVG: [`flows-catalog-lookup.svg`](arch/exports/flows-catalog-lookup.svg).

#### Price rescan

Actor: Collector. Trigger: Update prices. Outcome: refreshed market quotes,
price history and kit market snapshots, with a report of refreshed, unpriced,
failed and refused sets.

```mermaid
sequenceDiagram
    box rgb(254,252,232) Users
        actor Collector
    end
    box rgb(239,246,255) Internal — lego-tracker container
        participant UI as Svelte SPA
        participant API as Pricing API
        participant Service as Price Rescan Service
        participant Guard as RescanGuard
        participant DB as SQLite
    end
    box rgb(254,242,242) External / third-party
        participant Providers as Price providers
    end

    Collector->>UI: Update prices
    UI->>API: POST /api/pricing/refresh
    API->>Guard: try_start(owner)
    alt rescan already running
        Guard-->>API: None
        API-->>UI: 409 rescan_in_progress
    else admitted
        Guard-->>API: RescanPermit
        API->>Service: refresh_all(...)
        loop each owned set, up to 12 in flight
            Service->>Providers: keyed API first, public fallback
            Providers-->>Service: Quote or refusal
            Service->>DB: price_cache + price_history + kit snapshot
            Service-->>UI: progress via /api/pricing/refresh-status
        end
        Service-->>API: RescanReport
        API-->>UI: refreshed / unpriced / failed / refused
    end
```

Source: [`flows-price-rescan.mmd`](arch/flows/flows-price-rescan.mmd) ·
SVG: [`flows-price-rescan.svg`](arch/exports/flows-price-rescan.svg).

### Components and evidence

| Component | Responsibility | Evidence |
| --- | --- | --- |
| Frontend (Svelte 5) | Same-origin SPA, screens, API client, image lightbox | `frontend/src/`, `frontend/src/lib/api.ts` |
| HTTP API (Axum) | Route table, handlers, SPA fallback, security headers | `backend/src/api/`, `backend/src/main.rs` |
| Authentication / authorization | Cookie session extraction (`CurrentUser`), Argon2id, login throttle, owner scoping | `backend/src/session.rs`, `backend/src/auth.rs`, `backend/src/services/accounts.rs` |
| Domain services | Kits, copies, catalog, pricing, settings, stats, export | `backend/src/services/` |
| Repositories | All SQL queries and row mapping | `backend/src/repositories/` |
| Provider integrations | Brickset/Rebrickable/BrickOwl/BrickLink keyed APIs and public fallbacks | `backend/src/integrations/` |
| Image cache | Fetch-once raster image cache with a 5 MiB cap | `backend/src/images/` |
| SQLite | WAL database on `/data/lego.db` | `backend/src/state.rs`, `backend/migrations/` |
| Caddy edge | TLS termination, HSTS, ACME/explicit/self-signed fallback | `docker/caddy/entrypoint.sh`, `docker/docker-compose.prod.yml` |
| CI/CD | Lint/test/audit, diagram check, GHCR release, Strix SARIF, Renovate | `.github/workflows/`, `renovate.json` |

| Component | Class | Owner | Crosses trust boundary? | Evidence |
| --- | --- | --- | --- | --- |
| Collector | actor | user | — | browser interaction |
| Caddy edge | owned infra | self-hosted | yes — public HTTPS → private `web` | `docker/docker-compose.prod.yml` |
| `web` (Rust + SPA) | internal | us | — | `backend/src/main.rs`, `docker/Dockerfile` |
| SQLite / volumes | owned infra | self-hosted | — | `docker/docker-compose.prod.yml` |
| Brickset, Rebrickable, BrickOwl, BrickLink | external | third parties | yes — outbound HTTPS from server | `backend/src/integrations/` |
| GitHub Actions / GHCR / Code Scanning | third-party (SaaS) | GitHub | yes — CI runs on GitHub runners and pulls images to deploy host | `.github/workflows/` |
| Renovate App | third-party (SaaS) | Mend / GitHub App | yes — reads repo and opens PRs | `renovate.json` |
| External uptime/log/alerting stack | inferred | operator | yes — documented, not in repo | `docs/OPS.MD` |

Trust boundary assumptions: the `web` port 8000 is never published directly;
Caddy is the only public ingress and terminates TLS; `prd.env` and the Caddy
data volume hold secrets and must be protected; provider credentials are
write-only via the API and redacted from logs; CI secrets (`GITHUB_TOKEN`,
optional Strix/LLM keys) are scoped to workflows.

### Architecture observations

- **Single-process deployment:** the session purge loop and price-rescan tasks
  run inside the one `web` process; a second replica would duplicate the purge
  (idempotent) and need shared login-limiter/rescan state. Production Compose is
  intentionally one `web` replica.
- **SQLite is the single writer:** WAL allows concurrent readers, but writes
  serialize through the pool; image and catalog caches live in the same database,
  so cache growth contributes to database/backup size.
- **Blocking work is explicitly offloaded:** Argon2id, `ureq` provider calls and
  xlsx rendering run on `spawn_blocking`, keeping the async reactor responsive.
- **Cache/session data are tables, not separate services:** catalog cache, price
  cache/history, images, app settings and sessions all live in SQLite; there is
  no Redis/message broker.
- **Provider discovery is build-time generated:** `backend/build.rs` scans
  provider folders; adding a provider does not require editing a central list.
- **Operational observability is external:** the repo emits logs and
  `/api/healthz` only; uptime, aggregation and alerting are documented runbooks
  with inferred external collectors, not bundled components.

### Evidence / important files

```text
- backend/src/main.rs — bootstrap, migrations, background purge, listener
- backend/src/api/routes.rs — route table, SPA fallback, security headers
- backend/src/api/security.rs — CSP/headers and same-origin guard
- backend/src/services/ — domain rules and orchestration
- backend/src/repositories/ — SQL and row mapping
- backend/src/integrations/ — provider discovery, keyed APIs, public scrapers
- backend/src/images/ — image cache and 5 MiB fetch cap
- backend/migrations/ — SQLite schema history
- frontend/src/lib/api.ts — same-origin fetch wrapper
- docker/Dockerfile — multi-stage build
- docker/docker-compose.prod.yml — Caddy + web topology and volumes
- docker/caddy/entrypoint.sh — TLS certificate modes
- .github/workflows/ci.yml — lint/test/audit/frontend build
- .github/workflows/diagrams.yml — Mermaid render/check
- .github/workflows/release.yml — GHCR image publishing
- .github/workflows/strix.yml — optional Strix SARIF scan
```

## The data model, and why it is split this way

The central decision: **a set and a box are different things.**

```text
  kits (what a set IS)          copies (the boxes you OWN)
  ─────────────────────         ───────────────────────────
  set_number  "10305"           kit_id      ──▶ kits.id
  name        Lion Knights…     condition   sealed|complete|built|incomplete
  theme       Icons             quantity    3        ← identical duplicates
  piece_count 4514              paid        35000    ← recorded, else RRP
  retail      39999             value       45000    ← your appraisal, nullable
                                location    "Attic shelf B"
                                sold_at     nullable ← the ledger
```

If piece count and retail price lived on the copy, you would retype 4514 every
time you bought the same set twice, and correcting a typo would mean fixing N
rows. If what you paid lived on the kit, you could not own a cheap used copy and
a sealed one at the same time — which is exactly what a collection looks like.

`quantity` exists so three identical sealed polybags are one row, not three. It
is not an optimisation: it is the difference between a list you maintain and a
list you stop maintaining.

A copy's **Paid** uses the recorded purchase price when present — including an
explicit `0` for a free box (`purchase_price_recorded = 1`); a copy marked as a
gift (`is_gift = 1`) ignores any purchase price and uses the set's RRP/retail
price as its cost basis for gain, so a gift does not read as an artificial
full-value gain against €0; a blank/unrecorded purchase price falls back to the
set's RRP/retail price so imported or unpriced copies still show a meaningful
baseline, and `—` when neither is known. The fallback is multiplied by the copy
quantity and flows through the same aggregates as worth (list, kit detail,
dashboard, export).

The app tracks sets only; the former loose-parts table and part-catalog lookup
were removed (migration `0011` drops their tables and cached part images).

## Persistence: repositories own SQL

`backend/src/repositories/` is the only layer that executes SQL. Each aggregate
has a module (`kits`, `copies`, `stats`, `accounts`, `pricing`,
`catalog_cache`, `sessions`, `settings`, `images`, `health`) returning typed
rows or domain structs. Services own validation, ownership, pricing calculations
and error mapping; handlers parse and delegate. This keeps raw SQL auditable and
scoped without an ORM.

## Providers: optional keyed APIs with public fallbacks

External sources live in `backend/src/integrations/` behind one `Provider` interface with capability
flags and methods (`supports_catalog`, `supports_prices`, `supports_images`,
`canonical_image_key`, `image_urls`).
Each provider has one folder: `brickset/`, `rebrickable/`, `brickowl/`,
`bricklink/`. `public` holds keyless pages and image CDNs; `brickset/`
(catalog facts, RRP/introduction price), `rebrickable/` (catalog facts) and
`brickowl/` (current market prices) additionally expose optional `keyed` API
clients when their keys are set. The Brickset client pools comma-separated keys
from `BRICKSET_API_KEY` and `BRICKSET_API_KEYS`, rotates requests across them,
and cools down a key that hits its API limit for 60 minutes. The BrickLink folder keeps image-CDN access in
`public/` and adds the optional OAuth 1.0a price-guide client in `keyed/`; the
public page is never read for prices. When `BRICKOWL_API_KEY` is present,
`BrickOwlPublic` disables its price capability so the keyed API remains the only
BrickOwl price source and the mean does not count BrickOwl twice. When
`BRICKSET_API_KEY` is present, `BricksetPublic` disables its price capability so
the keyed Brickset API supplies the launch RRP without hitting the public page;
the Brickset API has no current New/Used values. Price lookups
ask keyed providers first; once one supplies a market figure for a set, public
price providers are skipped for that set. Every folder
exposes exactly one public provider (keyless, always configured) and at most one
keyed provider (`requires_credentials()`, configured only with its own key).
`build.rs` scans `src/integrations/*/mod.rs` and generates the module table and
`provider_folders()`; `discover_providers()` consumes that table and sorts keyed
providers ahead of public fallbacks. There is no hand-maintained provider list,
and provider identity is dynamic: each provider supplies `id()` and `label()`,
which travel with pricing provenance and cache entries instead of living in a
shared enum. The registries and image source resolver filter that set by
capability dynamically, so application code never names a provider. Shared
normalisers and wire types live in `integrations/model.rs`. The services only
see the normalised types (`SetPage`, `Quote`). Providers own the wire only;
validation, caching, provenance and collection rules stay in `services/`.
`tests/provider_discovery.rs` enforces the discovery and public/keyed contract
without hard-coding provider names.

| Capability | Keyed API provider | Public fallback / scraper |
| --- | --- | --- |
| Set facts | Brickset API (optional key), then Rebrickable API (optional key) | Public Brickset page, then Rebrickable CDN |
| Prices | BrickOwl API (market values, optional key); Brickset API (RRP, optional key); BrickLink API (sold price guide, optional OAuth) | Brickset and BrickOwl public pages |

`Provider::fetch_retail_price` supplies a standalone RRP; `CatalogRegistry` uses
it to fill a missing RRP from later catalog providers, and price rescans use it
when a kit with no recorded retail still needs an introduction price. The two
paths do not add that provider's market values to a catalog answer or mean.
| Set pictures | — | Keyless image CDNs, stored as bytes |

Keys are optional: an unset key marks that provider unconfigured and the registry
falls through to the public route. A configured API that fails also falls
through rather than blocking the form. Public scrapers are paced (750 ms; keyed
APIs 100 ms) so a pasted bulk import cannot burst a site into a 429. When a
public provider answers 429 it enters a short cooldown and refuses further
lookups fast instead of hammering the same wall through the rest of a rescan.

### In-app provider settings

`integrations/settings.rs` defines the effective `ProviderSettings` values
(credentials, Brickset public fallback/gap, BrickOwl country and optional
endpoint overrides for each provider plus the image CDN host) loaded from the
environment and overlaid with rows from the SQLite `app_settings` table
(migration `0015`). Provider folders expose `providers_with(settings)`; `build.rs`
generates `provider_folders_with(settings)` so the same discovery table builds
providers from effective settings instead of only env. `services::settings`
merges env + stored values, validates updates, persists them, rebuilds the
registry via `discover_providers_with` and swaps the image host override on
`images::Sources`. `Registry` owns a shared `RwLock` over its provider snapshot
and `replace()` swaps it for every clone, so saved credentials apply to
subsequent lookups without restarting the process; `main.rs` loads effective
settings at boot before constructing the registry and image sources.

`GET /api/settings` and `PUT /api/settings` require `CurrentUser`. Secrets are
write-only: the GET view for every credential is only `{configured, source:
"app"|"environment"|"none"}` (plus a Brickset `count`), never a value; PUT
returns the same view and never echoes inputs. In a PUT, absent fields stay
unchanged; a non-empty secret replaces the saved override; an empty secret
deletes the app override so the environment value (or none) applies again.
Every update is validated before anything is written: `brickset_public_gap_ms`
must be 1–3,600,000 ms (a zero or larger value is `invalid_setting`), secrets
are capped at 4,096 characters (the Brickset key pool at 16 KiB with its
newline/comma/semicolon separators), optional text at 2,048 characters and
BrickOwl country at 64, and control characters are rejected. A blank
`brickowl_country` stores an explicit empty override that disables the env
country. Optional endpoint fields return `null` when the provider default
applies; a blank PUT deletes the app override. Non-provider deployment config
(database, bind address, static dir, session cookies, bootstrap, logging) stays
env-only and is not exposed by the settings API.

## The catalog

Typing `4514` for Lion Knights' Castle by hand is the most tedious part of using a
tracker, and it is the one part a catalog can answer. So the app does — **with no
account or API key required**, and optional Brickset/Rebrickable keys (env or
the in-app **Settings** screen) for structured, nicer-to-share API paths.

Brickset's *public set page* needs nothing and carries RRP plus current New/Used
market values. When the keyed Brickset API is configured it is preferred for set
facts and RRP; the keyed Rebrickable API is next, with the public Brickset page
kept as the fallback. If the answering provider has no retail price, the
registry asks later catalog providers for a standalone RRP only and merges it
into the first provider's facts; a later provider's market figures are never
mixed into the catalog answer. Price rescans likewise ask unqueried providers
for a standalone RRP when a kit with no recorded retail still lacks an
introduction price, without adding public market values to the mean.

```text
  GET /api/catalog/set/10305
        │
        ├─ services::catalog::lookup     ← what happens to YOUR data
        │     │
        │     ├─ ProviderRegistry         ← discovered providers behind traits
        │     │     ├─ Brickset API       (keyed, when configured)
        │     │     ├─ Rebrickable API    (keyed, when configured)
        │     │     └─ Public Brickset    (keyless fallback)
        │     │     ├─ normalize_set_number   (10305 → 10305-1, before any request)
        │     │     ├─ cache hit? → answer, spend 0 requests, work offline
        │     │     └─ miss → 1 fetch on spawn_blocking → store permanently
        │     │
        │     └─ images::get              ← the picture, stored as bytes (max 5 MiB)
        │
        └─ ImportedKit { kit, RRP, market value, image_url, from_cache }
```

`GET /api/catalog/set/{number}` serves cached or freshly fetched facts; an
explicit refresh uses `POST /api/catalog/set/{number}/refresh` from the SPA (the
legacy `?refresh=true` GET remains for same-origin callers). Catalog lookups and
image cache fills are guarded by `api::security::SameOrigin`, which rejects
cross-site `Sec-Fetch-Site`/`Origin`/`Referer` requests with `403
cross_site_request` before any outbound request or cache write. Image responses
larger than 5 MiB (including gzip-expanded bodies) are rejected as transient
`image_unavailable` errors and never stored. Every response also passes through
`api::security::security_headers` for CSP, `nosniff`, `Referrer-Policy`,
`Cross-Origin-Opener-Policy` and `X-Frame-Options`; HSTS lives at the TLS proxy.

Five decisions that were not obvious:

| Decision | Why |
| --- | --- |
| **Parse `<dt>`/`<dd>` pairs, not prose** | The public-page fallback is a definition list. That structure is a contract the site has kept for years; a regex over "RRP £344.99" would break on the next layout tweak. Keyed API responses are JSON instead. |
| **Images as bytes in SQLite, not a URL** | A CDN can withdraw an image, and a collection maintained for years should not lose its pictures. It also means the browser never talks to a third party. |
| **No cache expiry at all** | A set's name and pieces never change, and the price fields are explicitly a snapshot (`fetched_at`). A TTL would only add a way to lose data and spend a request. Cache hits return the stored `fetched_at`, not the time of the request. |
| **Cache the misses too** | Some obscure or promo sets have no picture. Re-asking three CDNs on every page load would be slow and rude. `missing = 1` means "we looked" — but only after a confirmed miss, never after a 429 or a transient network error. |
| **Keys are optional, not required** | An unset key marks that provider unconfigured and the public route still answers, so a fresh install has the feature with no setup. |

Money and catalog facts stay separate. A lookup fills in what the catalog knows
and **never overwrites the retail price or notes you typed** — those are money you
actually spent. The catalog's RRP is offered only into an empty price field.
**Update existing entries** (Collection → Actions) refreshes facts for every live
kit, reusing a cached page when it already has the RRP (or the kit recorded one)
and re-reading only a cache row that lacks a needed RRP; it preserves entered
retail prices and notes.
While the catalog is available the kit form keeps those catalog-fact fields
read-only; they unlock for manual entry only when Fetch details recovers no set
facts (or the catalog is unavailable). Notes, paid, purchase date, storage and
copy notes stay editable; Worth now is filled automatically by catalog/price
scans rather than typed in copy forms.

The catalog's New and Used snapshots are kept as the kit's latest market data,
with the stored `fetched_at`. An explicit price rescan writes the same snapshot
shape (sealed mean / opened mean); whichever cache has the later `fetched_at`
wins. A copy's **Worth now** resolves in one order: an existing manual appraisal
when set through the API, else the latest market snapshot for its condition
(sealed → New, opened → Used), else the kit's retail price, else unknown (`null`,
shown as `—`) — never a fabricated €0.00. The copy row reports where that value
came from and whether the market snapshot is stale. Paid is manual, except that a
copy marked **Received as a gift** ignores any purchase price and uses the set's
retail price as its cost basis for gain (`paid_source = "gift"`, migration
`0014` adds `copies.is_gift`); copy rows label it `gift (retail price €…)`. The
Copy and Add-kit copy forms no longer expose a Worth now input; they submit
`value_cents: null`, leaving worth to be filled later by catalog/price scans.

Kit reads keep the preferred `condition` for exports and add `conditions`: one
bucket per owned condition with its live quantity, so Collection cards render
one counted condition tag per bucket and the list reads quantity and condition
together instead of collapsing a mixed set to one chip.

Pictures are served only to a `CurrentUser` session, even though they are not
collection data: the route can trigger an outbound CDN fetch and write a
permanent cache row, so anonymous callers must not be able to grow it. Pixels
are cached and served only for raster MIME types (SVG is rejected), responses
carry `X-Content-Type-Options: nosniff`, and a missing-image 404 carries
`Cache-Control` so a known miss is not re-requested on every page load.
`SetThumb` makes every loaded picture a keyboard-focusable trigger for the
app-wide `ImageLightbox`; the full-screen viewer closes on clicking the image
or backdrop, on Escape, or via its close button, and returns focus to the thumb.

## Prices

`/api/pricing` answers one question: what would this collection fetch **today**,
sealed and opened, against what LEGO asked for it at launch?

```text
  GET /api/pricing                      ← pure database read, 0 requests
        │
        ├─ services::pricing::list
        │     ├─ kits + live-copy counts      (the same "live" rule as `stats.rs`)
        │     └─ price_cache, one chunked IN query
        │           └─ per row: intro / unopened / opened + source + fetched_at
        │
        └─ PriceList { rows, sources, totals, stale_after_days }

  GET /api/pricing/refresh-status       ← owner's live full-scan progress, 0 requests
  POST /api/pricing/{set}/refresh       ← 1 request per source tried, set must be owned
  POST /api/pricing/refresh             ← 1 per owned set, up to 12 in flight, provider pacers stay on
```

Price rescans also append every market quote to `price_history`; the latest
quote lives in `price_cache`, and an empty rescan never wipes the last known
price. Each kit page reads `GET /api/kits/{id}/prices` for its retained history.
Its headline is the **3-day median** (collapsing each day to the newest known
value per condition, then taking the median) and shows the source labels behind
that window; history rows list each source's own figure separately. Adding a
kit also triggers that set's one-set price refresh by default in the Add kit
form, while a price failure never blocks saving the kit.

The UI is `PriceOverview`, a compact panel embedded in the light Grafana-style
Dashboard board — not a separate navigation destination or popup. Its two price
columns (sealed and opened) come from `/api/stats` (`by_condition` value/paid
plus the kit and total spent totals), so they match Collection worth and Spent
on kits in the stat strip; the combined total is not repeated. `GET /api/pricing`
is read only to know which sets need a fresh quote for the update notice and
report. The panel shows the two columns, update status and final report, and
does not repeat the per-set table; the Collection list and kit detail carry each
set's New/Used estimates and Worth now. **Actions → Update prices** in the
Collection header starts the full scan; the shared `priceScan` state also drives
the Current prices panel on the Dashboard. While it runs, the app polls
`refresh-status` for a determinate progress bar (or an indeterminate preparing
state), every in-flight set with its code and title, the APIs queried so far
and their active count, and the refreshed/unpriced/failed counts, then renders
the final report. The status is
read from the same per-owner `RescanGuard` permit that holds the one-per-owner
lock, so it is owner-scoped and disappears when the permit drops.

| Column | Where it comes from |
| --- | --- |
| **Introduction** | the answering source's RRP, else the retail price recorded on the kit |
| **Sealed** | `New` from the source that answered |
| **Opened** | `Used` / `New (Complete)` from the source that answered |

Price sources are asked **in discovery priority order**: keyed providers first.
When keyed providers together answer both New and Used, public fallbacks are
skipped for that set, so with `BRICKOWL_API_KEY` a normal rescan gets current
market values from the BrickOwl API and does not query the public price pages.
When a condition is still missing, every configured public source is asked and
the shown figures are the **mean** of the values discovered. With
`BRICKSET_API_KEY` set, `BRICKSET_PUBLIC_PRICES=true` is the opt-in for that
public fallback; requests are spaced by `BRICKSET_PUBLIC_GAP_MS` (default 3000
ms) and a 429 triggers a 15-minute cooldown. Two marketplaces
disagreeing about what a box is worth is information, so the aggregate keeps
every figure and reports both their mean and its workings. Brickset prices are
**public web-page scrapers** behind the same `Provider` interface as any
provider: no account, no API key, no OAuth. The keyed Brickset API contributes
the launch RRP/introduction price from `LEGOCom` (it has no current New/Used
values), and when `BRICKSET_API_KEY` is set the public Brickset page no longer
supplies prices. BrickOwl uses its official API when `BRICKOWL_API_KEY` is set
(the keyed provider wins when it answers; its public page is the keyless
fallback) and only contributes EUR-priced lots because the API does not convert
currencies. BrickLink's public page is never asked for prices; with all four
OAuth 1.0a credentials set, the keyed BrickLink API contributes EUR sold
price-guide averages for New and Used sets and is otherwise unconfigured. Its
public provider supplies only the image CDN.

| Priority | Source | Sealed | Opened | RRP |
| --- | --- | --- | --- | --- |
| Keyed | BrickOwl API (when keyed) | cheapest `New (Sealed)` lot | cheapest `New (Complete)` lot | no |
| Keyed | Brickset API (when keyed) | — | — | `LEGOCom` RRP |
| Keyed | BrickLink API (when OAuth credentials set) | sold guide New avg | sold guide Used avg | — |
| Public fallback | Brickset public (keyless/no API key) | `Current value → New` | `Current value → Used` | yes |
| Public fallback (no key) | BrickOwl public | cheapest `New (Sealed)` lot | cheapest `New (Complete)` lot | no |

In the keyless public fallback, BrickOwl's public page cannot answer from the
app today, and that fact was measured rather than assumed:

- **BrickOwl**'s public catalog page serves `curl` (200, ~70 KB, real euro lot
prices) but answers **403 to the Rust client** consistently, seconds apart from a
successful `curl`. That is TLS-fingerprint / WAF bot filtering, not rate limiting,
and the load was identical. Setting `BRICKOWL_API_KEY` uses BrickOwl's official
API instead (the key needs BrickOwl catalog access); the public page remains the
keyless fallback. The client is left as it is: impersonating a browser
fingerprint to defeat a bot wall is evasion, and this app asks public pages
politely rather than pretending to be Chrome.

So in the keyless fallback **Brickset normally carries the mean on its own**,
and BrickOwl is asked and reported as silent. A source that returns no figure
contributes nothing to the mean, and the row names only the sources that did.
With `BRICKOWL_API_KEY` set, the keyed BrickOwl response is used directly and
Brickset is not asked while that figure exists. `examples/price_probe.rs` is how
you find out if a public page has changed.

A refusal is not hidden: `POST /pricing/refresh` returns `refused`, naming each
source that answered with an error and how many sets it refused, and a single-set
refresh returns `refused_sources` on the row. Refusals are retained even when
every source fails for a set, so a set recorded in `failed` still contributes to
the refused-source counts. Without it a blocked source would be invisible — the
mean would quietly cover fewer figures than the screen's source list suggests,
and nobody could tell a one-source mean from a two-source one.

The **introduction price is never averaged**: it is a fact (LEGO's shelf price),
so the first source that publishes one wins and a later source cannot overwrite
it. That is the one place the aggregate does not take a mean.

Because the sources differ, **the figure carries its provenance per condition**:
`sealed_sources` and `opened_sources` hold each source's own number, so the screen
can show "mean of Brickset and BrickOwl" and back it with the workings on hover.
A table that said "from Brickset" over a BrickOwl number would be a lie, so
`price_cache` stores the quote with each value's source attached.

Five decisions are deliberate:

| Decision | Why |
| --- | --- |
| **Reading spends no request** | The table is answered entirely from `price_cache`. A screen that cost sixty requests per visit would be a scraper with a UI, and it would stop working offline. |
| **The price cache is separate from the catalog cache** | `catalog_cache` holds a `SetPage` — what a set *is*. A quote is a different fact with different provenance and a different lifetime. One table would let a rescan overwrite the RRP the kit form relies on, and let one source's figure masquerade as another's. |
| **A rescan is scoped to a set you own** | Otherwise `POST /pricing/{anything}/refresh` is an open proxy for hammering the sources, and the cache is keyed by set number rather than by owner — so serving another collector's row would leak a write path, not just a read. |
| **A full rescan is concurrent, bounded and one-per-owner** | Up to 12 sets are in flight at once so network waits and different APIs overlap, while each provider's pacer still spaces requests to that host; `state::RescanGuard` refuses a second run for the same owner with `409 rescan_in_progress`, and its permit carries live owner-scoped progress (`active_sets`, per-source active/queried counts) for the Dashboard. |
| **A failed set does not abort the run** | Three named failures out of sixty is a complete answer; an aborted run at set 3 leaves no record of where it stopped. The report carries the set number, the stable code and the message. |
| **A set with no figure is not a refreshed set** | `refreshed` counts sets that now carry a market figure; a page that was read but had no price is counted in `unpriced`. Reporting the second as the first is how a screen claims a total the rows below it do not support. |

The market figure is a **snapshot**, not a live quote, which is why `fetched_at`
travels with every row and `is_stale` is computed at `stale_after_days = 30`. A
stale quote is still shown — it is the last thing a source said, and hiding it
would be worse than labelling it.

A missing number is `null`, never `0`: a set nobody has looked up reads as "no
price" and is reported in `totals.sets_priced` rather than counted as worthless.
That is what lets the UI say "prices known for 8 of 11 sets" instead of quietly
understating the collection.

### The headline

These are the `GET /api/pricing` API totals; the Dashboard cards use `/api/stats`
so they match Collection worth and Spent on kits. The API totals carry three
figures, each with a signal and a percentage:

| Figure | What it is |
| --- | --- |
| `unopened_cents` | every sealed mean × the **sealed** boxes owned |
| `opened_cents` | every opened mean × the **opened** boxes owned |
| `combined_cents` | sealed + opened: the whole collection sold both ways |

Each condition multiplies by its **own** box count, never by the set's total. A
set held as one sealed and one opened box contributes one box to each figure; a
sealed-only set contributes nothing to the opened one. `sealed_boxes` and
`opened_boxes` are reported so the screen can print the count each card covers,
and they sum to `copies` because every box is exactly one of the two.
`sealed_boxes_priced` / `opened_boxes_priced` narrow that to the boxes the figure
actually covers — a set with no market price is owned but uncounted — so a card
cannot caption four priced boxes as if it covered the eight you own.

Each has `*_gain_cents` (signed) and `*_gain_pct` (signed whole percent, `null`
when there is nothing to divide by). The percentage is computed against the
introduction price of the **same boxes** the market figure covers, never the whole
collection's — comparing different boxes would make the percentage a fiction.
`combined_intro_cents` is that same base for the combined card, so the euro amount
printed on the card and the percentage beside it always describe one set of boxes.
A small loss rounds to `0%` only when it really is flat to the percent; the euro
amount is always shown beside it, so the percentage can never be the only claim.

## The totals

Four rules, implemented in `src/services/stats.rs` and repeated in the kit
aggregate query so the dashboard and the list can never disagree:

| Rule | Where |
| --- | --- |
| A **live** copy is not deleted and not sold | both |
| A copy whose kit is soft-deleted is unreadable, unwritable and uncounted | `copies.rs`, `stats.rs` |
| **Pieces** = Σ(copy qty × set pieces) | `stats.rs` |
| A copy is worth its **appraised value, else latest market for its condition, else retail**, × qty | both |
| **Paid** = recorded purchase price (0 included), gift uses retail, else RRP/retail, × qty (or `null`/`—` if neither exists) | both |
| **Worth** = live kit copies | `stats.rs` |

`sold_at IS NOT NULL` is what removes a copy from the worth without deleting its
row. That is the whole reason selling is a column and not a delete. Unknown copy
values are `null` in the response and shown as `—`; totals sum only known values.
The latest market snapshot is stored on the kit (`market_new_cents`,
`market_used_cents`, `market_fetched_at`) and is written by catalog lookups and
price rescans only when its `fetched_at` is newer, so the two caches cannot move
worth backwards. Soft-deleting
a kit hides every copy under it consistently: list/detail queries omit them,
updates and sales reject them, the export leaves them out, and `sold_totals`
excludes sold copies of deleted kits so the sold ledger agrees with the rest of
the dashboard.

## Export

`GET /api/export.xlsx` → `services/export/` → one workbook, three sheets. It
calls `stats::collection_stats`, `kits::list_kits`, and `copies::list_copies` —
the identical functions the screens call — so the file is a *view* of the
collection, not a parallel calculation that can drift.

```text
  stats.rs      ─┐
  kits.rs        ├─→ export::build → spawn_blocking(render) → Vec<u8> → .xlsx
  copies.rs     ─┘        │
                          └─ money(): cents → f64, exactly once
```

Two decisions are worth keeping:

- **Values, not formulas.** A `=SUM(Sets!J:J)` would be recomputed by Excel
  against whatever the reader did to the rows, and its answer would not be ours.
  The Summary sheet states that its totals are values covering live copies only.
- **Sold copies of live kits are in the file.** They are dimmed and marked `Sold`
  rather than omitted, because a ledger that quietly drops rows is not a ledger.
  The totals exclude them, exactly as the dashboard does. Copies belonging to a
  soft-deleted kit are omitted with that kit, matching every other read path.

Rendering runs on a blocking thread: `rust_xlsxwriter` is synchronous and a large
collection would otherwise hold a runtime worker.

## Request lifecycle

```text
  POST /api/kits
    │
    ├─ CurrentUser::from_request_parts   ← session cookie → sha256 → sessions row
    │      missing/expired → 401 {"error":{"code":"not_authenticated",…}}
    │
    ├─ handler (api/)                  ← parse only
    │
    ├─ services::kits::create_kit        ← rules: validate, dedupe
    │      ├─ repositories::kits::find_listed_id_by_set_number
    │      ├─ repositories::kits::insert_kit
    │      └─ get_kit → repositories::kits::find_kit
    │      violation → ServiceError      → 400/409 {"error":{"code",…}}
    │
    └─ 201 KitOut
```

Authentication is a **type**, not a guard: a handler that touches collection data
takes `CurrentUser`, so there is no route in the table that can be written
without it. Ownership is a parameter of every service call, never read from the
request. The router wraps every response with baseline security headers, and
catalog/image handlers also require `SameOrigin` (see the catalog section).

## Sessions

```text
  cookie: 32 random bytes, hex          (the browser holds this)
  db:     sha256(cookie)                (a leaked read cannot be replayed)
  expiry: epoch seconds in SQL          (not a string compare)
```

Passwords are Argon2id. Login answers the same message for "no such account" and
"wrong password", and runs a dummy verification when the account is missing so
the timing matches. Passwords must be 8–128 Unicode characters (both bounds count
characters, not bytes) before hashing, so a megabyte-scale body cannot be turned
into a KDF workload. An authenticated `POST /api/auth/password` re-verifies the
current password (offloaded Argon2id, sharing the login throttle), validates the
new password against the same policy, rejects reusing the current password
(`password_reused`), and atomically updates the hash and deletes every session
for the account; the handler then issues a fresh session cookie for the caller
so other devices are signed out. Registration,
authentication and the login throttle all share `accounts::normalise_email`
(`trim().to_lowercase()`), so non-ASCII addresses cannot produce different
throttle and authentication keys. Failed attempts are throttled per email
(`state::LoginLimiter`, 5 per 5 minutes, `429 too_many_attempts`): admission
atomically reserves an in-flight slot before the awaited Argon2 check closes the
concurrent-burst race, entries are keyed by fixed-size SHA-256 digests, and the
live-key map is bounded with oldest-first eviction. The login route validates
email length/shape (254-byte cap) and caps the request body at 16 KiB, so
oversized addresses cannot be stored or amplified. Expired sessions are purged
at boot and every 6 hours while the server runs.

Cacheable external lookups (catalog set and image) take a striped
`state::KeyedLocks` stripe keyed by the **canonical** request key (normalised set
number, canonical image key), so aliases of the same resource share one lock and
two concurrent cold requests do not both hit the upstream; the second re-reads
the cache after the first finishes.

On the frontend, `api.ts` maps both `TimeoutError` (`AbortSignal.timeout()`) and
`AbortError` to the timeout error, and only sets `sessionExpired` after a session
existed — an initial `/me` 401 is simply logged out, not an expired session.

## Single-account by design

Registration is open only while `users` is empty. After that it answers 403: on a
personal instance, a second account is a second invisible collection, not a
feature. The first-account insert checks emptiness in the same SQL statement
(`INSERT ... SELECT ... WHERE NOT EXISTS (SELECT 1 FROM users)`), so concurrent
registration requests cannot both pass a prior count check. The first account
comes from `BOOTSTRAP_EMAIL`/`BOOTSTRAP_PASSWORD` or from the in-app form,
whichever happens first. The placeholder `BOOTSTRAP_PASSWORD` shipped in
`prd.env.example` is rejected at startup before an account is created.

## Frontend

No router library — `src/lib/router.ts` is 40 lines over `history` +
`popstate`, which is all the screens need. The nav has Dashboard, Collection and
Settings; the Dashboard includes the `PriceOverview` price tiles directly, so
there is no separate prices route. Data lives in `src/lib/stores.ts`:
mutations call `refresh()` rather than patching in place, because the totals are
the backend's answer and recomputing them client-side is how the two views drift
apart.

`routes/Settings.svelte` is the condensed in-app provider settings form, with
every field marked optional (nothing is required; keyless fallbacks keep
working). `components/SecretSettingField.svelte` renders each write-only secret
field, its configured/source badge and an explicit remove action for app-saved
values. Secret inputs are password fields (the Brickset key pool is a textarea)
that start blank and are never populated from `GET /api/settings`: the response
only carries status badges, so a saved key cannot be read back. On save the
client sends non-secret toggles/options, optional endpoint overrides (blank
clears the app override) and non-blank secret inputs (blank secrets are omitted
so they keep their saved value); a successful response clears the secret inputs
and updates the badges. When a credential's status source is `app`, an explicit
Remove action sends an empty string for that field to delete the app override
and fall back to the environment. An `Advanced endpoint overrides` disclosure
holds the optional provider/FX/image endpoint fields; deployment config such as
database, bind address, session cookies or logging stays env-only. The form
validates the positive whole-number gap client-side and shows loading, retry and
error states. Below the provider form, the same screen has a separate
**Change password** form (current, new and confirm password) that validates match/length
client-side, posts to `/api/auth/password`, clears the fields, flashes success
and shows the server error inline on failure; other sessions are signed out by
the rotation.

### Bulk import

`components/BulkImportModal.svelte` turns a pasted list of set numbers into kits.
It auto-previews each ready number after a short debounce, sequentially calling
`GET /catalog/set/<number>` and storing the match in its row (`ready` /
`notfound` / `failed`) so the user sees facts before importing. Import then
saves only ready matches with `POST /kits` and `POST /kits/<id>/copies`, reusing
the preview result with no second catalog read. Choosing **No copies** skips
the copy POST and adds the kit alone. That is a deliberate trade: no batch
endpoint hides progress, and a retry after a run re-reads the catalog except a
kit that saved whose copy failed, which repeats only the copy. Help copy stays
in tooltips rather than paragraphs above the form.

The rules worth knowing live in `lib/bulkImport.ts` and are unit-tested there:
what can be a set number, when two pasted numbers are the same set (`10305` and
`10305-1` are), which entries are skipped because you already own them, and the
50-set ceiling that keeps a cold cache under a minute of requests. The plan is
**frozen** when a run starts: the `refresh()` at the end puts the new kits into
`$kits`, which would otherwise re-classify them as already owned and empty the
results list as it filled.

