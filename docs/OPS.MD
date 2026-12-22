# Operations

## Deploy

The image is built once in GitHub Actions and pulled; the deploy host never
compiles anything. CI (`.github/workflows/ci.yml`) runs the local lint and test
gates plus the frontend build on every pull request and push to `main`, but does
not build or publish a container image. `.github/workflows/diagrams.yml` checks
that the Mermaid diagrams under `docs/arch/` have current SVGs on PRs and
regenerates them on `main`; run `make diagrams` locally after editing a `.mmd`
source. The release workflow
(`.github/workflows/release.yml`) builds `docker/Dockerfile` (`runtime` target)
and publishes it to GHCR as `ghcr.io/someniak/lego-tracker`:

- Pushing a version tag (`v*`, e.g. `v1.2.3`) publishes `1.2.3`, `1.2`, `latest`
  and a `sha-<short>` tag.
- Manual `workflow_dispatch` builds the dispatched branch and publishes branch /
  `sha-<short>` tags without moving `latest`.
- It authenticates with the workflow `GITHUB_TOKEN` (`packages: write`).

The repository is public and the GHCR package should be **public** too, so the
deploy host can pull anonymously without a registry login. If you keep the
package private, run `docker login ghcr.io` on the deploy host with a token that
has `read:packages` (or configure Compose pull credentials) before `make prod-up`.

Production runs two containers: `web` (the app, internal port 8000) behind
Caddy, which terminates TLS and is the only published service. `web` is never
published directly. `WEB_PORT` publishes Caddy's HTTPS port on the host (default
5001 -> container 443); an optional HTTP -> HTTPS redirect port (host 80 -> 80)
can be enabled by uncommenting its mapping in `docker/docker-compose.prod.yml`.

```bash
cp prd.env.example prd.env      # set BOOTSTRAP_PASSWORD, WEB_PORT and TLS mode
make prod-up                    # pull the GHCR image + Caddy and start
```

`IMAGE_TAG` selects the published tag (`latest` by default; set
`IMAGE_TAG=v1.2.3` in `prd.env` to pin a release). `make build-image` builds a
local `:dev` image and `make prod-up-local` runs the stack with it for local
verification; that is not the deploy path.

The app container runs as uid 10001 and listens on 8000. Complete the first-owner
bootstrap before exposing `WEB_PORT`: the example placeholder in
`prd.env.example` is rejected at startup with an explicit error before an account
is created, and once that account exists registration is closed.

### TLS certificates

Caddy picks exactly one certificate mode at startup, in this order:

1. **Explicit certificate** — mount a certificate chain and private key by
   placing them in `docker/caddy/tls/` (gitignored) and setting both
   `TLS_CERT_FILE` and `TLS_KEY_FILE` to their in-container paths, for example
   `/etc/caddy/tls/fullchain.pem` and `/etc/caddy/tls/privkey.pem`. Setting only
   one, or setting paths that are not readable, aborts startup with an error.
   Replace the files and restart `caddy` to rotate.
2. **Public ACME** — set `ACME_DOMAIN` and optionally `ACME_EMAIL`, and publish
   standard port 443 (`WEB_PORT=443`; optionally publish 80 for HTTP-01 and the
   redirect). Caddy obtains and renews the certificate; its account state and
   certificates live in the `lego-tracker-caddy-data` volume.
3. **Local self-signed fallback** — the default when neither mode above is
   configured. Caddy's internal CA issues a server certificate for `TLS_DOMAIN`
   (default `localhost`; set it to your LAN hostname or IP before first start).
   The root CA, intermediate and server certificate persist in the
   `lego-tracker-caddy-data` volume under
   `/data/caddy/pki/authorities/local/` and are reused across restarts and
   upgrades. Export and trust the root CA in clients that connect:

   ```bash
   docker compose --project-directory . --env-file prd.env \
     -f docker/docker-compose.prod.yml \
     cp caddy:/data/caddy/pki/authorities/local/root.crt ./lego-tracker-local-ca.crt
   ```

   Import that file into the browser/OS trust store (or pass it to `curl
   --cacert`). Rotate the local CA by stopping Caddy, deleting its local PKI
   directory from the volume, starting Caddy again, and re-exporting/re-trusting
   the new `root.crt`:

   ```bash
   make prod-down
   docker run --rm -v lego-tracker-caddy-data:/data debian:bookworm-slim \
     rm -rf /data/caddy/pki/authorities/local
   make prod-up
   ```

   The local CA private key in that volume is sensitive; protect the volume the
   same way as `prd.env` and backups.

All HTTPS responses carry `Strict-Transport-Security` from Caddy. Application
response headers are handled separately in the backend.

## Memory

Measured on the release binary, not estimated. A realistic collection (14 sets,
15 copies, 24 cached images):

| Stage | RSS | Peak RSS |
| --- | --- | --- |
| Boot, before any request | 8.4 MB | 8.4 MB |
| After login | 8.6 MB | 27.2 MB |
| Every read endpoint | 8.8 MB | 27.2 MB |
| Serving cached images | 9.4 MB | 27.2 MB |
| Building an .xlsx | 11.6 MB | 27.2 MB |

**The 27 MB peak is Argon2id, and it is not a leak.** The `argon2` crate's default
is `m_cost = 19456` KiB: the first password verification maps a 19 MiB buffer and
allocator policy keeps it. It is flat after that — six more logins, five failed
ones, and eight simultaneous logins all sit at ~28 MB, so concurrency does not
multiply it. Peak RSS returns to 8.4 MB only on restart.

**The collection size is almost irrelevant.** 1,000 kits + 1,000 copies (a 341 KB
`/api/kits` payload) sat at 9.4 MB, against 8.8 MB for the small one. Memory
tracks the *request*, not the row count: nothing is cached in RAM, and the
permanent caches are bytes in SQLite.

Worst case observed: **68 MB** under 64 concurrent mixed requests with all 8 pool
connections open and 23 threads. Virtual size reaches ~1.9 GB, but that is thread
stacks and glibc arenas, not resident.

So: **budget 128 MB, expect 9 MB**. `docker/docker-compose.prod.yml` sets
`mem_limit: 128m` on both `web` and `caddy`, and caps container logs with
Docker's `json-file` rotation (10 MB per file, 3 files per container).

### What was tried, and what did not work

- **`MALLOC_ARENA_MAX=1` + `MALLOC_TRIM_THRESHOLD_`** — no measurable RSS change
  (only virtual size dropped). Do not bother.
- **Shrinking the pool to 4 connections** — worst case went 63.7 MB to 63.6 MB,
  i.e. nothing. The pool size is a concurrency knob, not a memory one. Reverted.
- **`panic = "abort"`** — saves ~1 MB of binary but breaks the design: the export
  and catalog paths run work in `spawn_blocking` and turn a `JoinError` into a 500.
  That needs unwinding; under `abort` one panic kills the whole server. Not used.

What *did* work is `[profile.release]` in `backend/Cargo.toml`:

| Build | Binary | RSS |
| --- | --- | --- |
| defaults | 13.37 MB | 8.9 MB |
| `strip = true` | 10.37 MB | 8.7 MB |
| `strip` + `lto = "thin"` + `codegen-units = 1` | 9.20 MB | 7.9 MB |

## Monitoring and alerting

### Uptime check

`GET /api/healthz` is unauthenticated and cheap. It answers
`200 {"status":"ok"}` only after a real `SELECT 1`; a broken or unreachable
database answers `503 {"status":"degraded"}`. It proves the process is listening
and SQLite answers, not that outbound providers, disk space or login work.

Probe `https://<host>/api/healthz` from **outside** the deploy host every 60 s
with a 5 s timeout, require HTTP 200 and `"status":"ok"`, and alert after three
consecutive failures (or a two-minute `for:` window):

```bash
curl -fsS --max-time 5 https://lego.example.com/api/healthz | grep -q '"status":"ok"'
```

Any external uptime monitor works (Uptime Kuma, Better Stack, healthchecks.io,
or a blackbox exporter). The image's `HEALTHCHECK` and Compose healthcheck use
the same route, but Docker only marks the container `unhealthy`; it does not
restart an unhealthy container, so the external check is what alerts you.

### Logs: aggregation and rotation

The backend logs to stdout/stderr through `tracing` (`RUST_LOG`, default
`info`), so Docker captures the container log. `make prod-logs` follows it.
The default Docker `json-file` driver grows without bound unless log options are
set; bound it at the daemon level or per service (the production Compose file
should carry the same options):

```json
{
  "log-driver": "json-file",
  "log-opts": { "max-size": "10m", "max-file": "3" }
}
```

`/etc/docker/daemon.json` changes require a Docker daemon restart. Confirm what
is actually active:

```bash
docker info --format '{{.LoggingDriver}}'
docker inspect --format '{{json .HostConfig.LogConfig}}' \
  "$(docker compose --project-directory . --env-file prd.env -f docker/docker-compose.prod.yml ps -q web)"
docker inspect --format '{{.LogPath}}' \
  "$(docker compose --project-directory . --env-file prd.env -f docker/docker-compose.prod.yml ps -q web)"
```

Expect rotation at roughly 30 MB per container (or a capped journald), and
ship logs off-host for retention and search — for example Loki + Promtail,
Vector, Fluent Bit, or the Docker `syslog`/`gelf` driver. Keep the log store
access-controlled: logs contain account email addresses and request errors
(never passwords or saved provider secrets — those are write-only and outbound
URLs are redacted), but they are still operational data. Never paste `prd.env`,
saved keys, or a database backup into a log line.

### Container restarts, OOM and backup failures

Compose sets `restart: unless-stopped`, which hides crash restarts until you
look. Check the container state directly:

```bash
docker inspect --format 'oom={{.State.OOMKilled}} restarts={{.RestartCount}} exit={{.State.ExitCode}} status={{.State.Status}}' \
  "$(docker compose --project-directory . --env-file prd.env -f docker/docker-compose.prod.yml ps -q web)"
docker events --filter container=lego-tracker-web --filter event=die --filter event=oom
```

Alert when:

- `OOMKilled=true` or the exit code is `137` (SIGKILL, usually the memory limit);
- the container restart count increases or Docker health status is `unhealthy`;
- `/api/healthz` fails (the uptime check above);
- a backup job exits non-zero, or no successful backup ping arrives within the
  expected schedule (for example 26 hours for a daily 03:15 backup).

With Prometheus/cAdvisor, these rules cover restarts, OOM kills and the probe
(adjust the label selectors to your exporter):

```yaml
groups:
  - name: lego-tracker
    rules:
      - alert: LegoTrackerDown
        expr: up{job="lego-tracker"} == 0
        for: 2m
      - alert: LegoTrackerContainerRestarted
        expr: changes(container_start_time_seconds{name=~".*lego-tracker.*web.*"}[15m]) > 0
        for: 0m
      - alert: LegoTrackerOOMKilled
        expr: increase(container_oom_events_total{name=~".*lego-tracker.*web.*"}[5m]) > 0
        for: 0m
      - alert: LegoTrackerDiskSpace
        expr: (node_filesystem_avail_bytes{mountpoint="/"} / node_filesystem_size_bytes{mountpoint="/"}) < 0.2
        for: 15m
```

Backups need their own failure alert because a broken cron job is silent. Run
the backup from a small wrapper with `set -euo pipefail`; a dead-man's-switch
like healthchecks.io alerts when the success ping stops arriving, and the
wrapper's non-zero exit plus cron mail covers immediate failures:

```sh
#!/bin/sh
# /usr/local/sbin/lego-backup.sh — /etc/lego-backup.env sets BACKUP_PING_URL.
set -euo pipefail
cd /opt/lego-tracker
make server-backup
curl -fsS --max-time 10 -o /dev/null "$BACKUP_PING_URL"
```

```cron
15 3 * * * . /etc/lego-backup.env && /usr/local/sbin/lego-backup.sh >> /var/log/lego-backup.log 2>&1
```

Also alert on disk usage above 80% for `/data` and the backup volume: a full
disk both stops backups and can break SQLite writes. Backup snapshots are
secret-bearing (they contain `app_settings` secrets), so restrict who can read
the alert channel and backup files.

## Environment

For local development, `dev.env` is optional and gitignored: copy
`dev.env.example` to `dev.env`, and `make dev` / `make dev-up` load it through
Compose's optional `env_file` while `make run-backend` sources it. Without the
file the keyless public fallbacks are used. Production uses `prd.env` instead.

| Variable | Default | Notes |
| --- | --- | --- |
| `DATABASE_URL` | `sqlite://data/lego.db` | Container uses `sqlite:///data/lego.db` on the volume |
| `BIND_ADDR` | `0.0.0.0:8000` | |
| `STATIC_DIR` | `../frontend/dist` | Where the built SPA lives |
| `SESSION_COOKIE_NAME` | `lego_session` | |
| `COOKIE_SECURE` | `false` | **Must be `true` in production** |
| `SESSION_TTL_SECS` | `2592000` (30 days) | |
| `BOOTSTRAP_EMAIL` / `BOOTSTRAP_PASSWORD` / `BOOTSTRAP_NAME` | unset | Creates the first account **once**, only when `users` is empty |
| `BRICKSET_API_KEY` | unset | Optional keyed Brickset API for set facts, RRP and price-row introduction (replaces the public price fallback when set unless `BRICKSET_PUBLIC_PRICES=true`) |
| `BRICKSET_API_KEYS` | unset | Optional comma-separated additional Brickset API keys, combined with `BRICKSET_API_KEY` into one round-robin pool; a key that hits its API limit is skipped for 60 minutes |
| `BRICKSET_PUBLIC_PRICES` | `false` when Brickset API keys are set, otherwise enabled | Re-enable the public Brickset price fallback for conditions missing from keyed sources |
| `BRICKSET_PUBLIC_GAP_MS` | `3000` | Minimum spacing between public Brickset requests; public page can still answer 429 |
| `BRICKSET_API_BASE_URL` | `https://brickset.com/api/v3.asmx` | Dev-only override for a fixture or mock |
| `REBRICKABLE_API_KEY` | unset | Optional keyed Rebrickable API for set-fact lookup (fallback after Brickset API) |
| `REBRICKABLE_BASE_URL` | `https://rebrickable.com/api/v3` | Dev-only override for a fixture or mock |
| `BRICKOWL_API_KEY` | unset | Optional keyed BrickOwl API for prices (replaces its public page when set) |
| `BRICKOWL_API_BASE_URL` | `https://api.brickowl.com/v1` | Dev-only override for a fixture or mock |
| `BRICKOWL_COUNTRY` | unset | Optional country sent to BrickOwl availability lookups |
| `BRICKOWL_FX_URL` | `https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml` | Dev-only override for the ECB daily GBP/EUR reference XML used to convert BrickOwl price history |
| `CATALOG_BASE_URL` | `https://brickset.com/sets` | Only for local development against a saved page. The public Brickset fallback |
| `BRICKOWL_BASE_URL` | `https://www.brickowl.com/catalog` | Only for local development. The public BrickOwl price fallback |
| `BRICKLINK_CONSUMER_KEY` | unset | Optional BrickLink API OAuth 1.0a consumer key for the official price guide |
| `BRICKLINK_CONSUMER_SECRET` | unset | Optional BrickLink API OAuth consumer secret |
| `BRICKLINK_TOKEN_VALUE` | unset | Optional BrickLink API OAuth token value |
| `BRICKLINK_TOKEN_SECRET` | unset | Optional BrickLink API OAuth token secret |
| `BRICKLINK_API_BASE_URL` | `https://api.bricklink.com/api/store/v1` | Dev-only override for a fixture or mock |
| `IMAGE_BASE_URL` | unset | Only for local development. Rewrites every image CDN host, keeping the path |
| `RUST_LOG` | `info` | |

The provider credential, option and endpoint override variables above are
environment defaults/fallbacks. All of them can be changed from the in-app
**Settings** screen (`GET`/`PUT /api/settings`) and are marked optional there —
nothing on the screen is required because keyless public fallbacks keep working.
A value saved in the app overrides the environment value for the running process
and is reloaded without a restart. Environment variables remain useful for the
first boot and for deployments managed entirely by env files. Non-provider
deployment variables (`DATABASE_URL`, `BIND_ADDR`, `STATIC_DIR`, session cookie
settings, `BOOTSTRAP_*`, `RUST_LOG`) stay environment-only and need a restart.

### In-app provider settings

`GET /api/settings` returns only non-secret options and optional endpoint
overrides plus, for each credential, a write-only status (`configured`,
`source`: `app` / `environment` / `none`, and a `count` for the Brickset key
pool). It never returns a secret value. `PUT /api/settings` accepts any subset
of the settings fields; absent fields are unchanged, a non-empty credential
replaces the saved secret, and an empty credential deletes the app override so
the environment value (if any) is used again. Optional endpoint fields
(`brickset_api_base_url`, `brickset_public_base_url`, `rebrickable_api_base_url`,
`brickowl_api_base_url`, `brickowl_public_base_url`, `brickowl_fx_url`,
`bricklink_api_base_url`, `image_base_url`) use `null` in GET when the default
applies; a blank PUT clears the app override. Their defaults are the public
provider URLs documented above (or `IMAGE_BASE_URL` for local fixtures).

Saved values live in the SQLite `app_settings` table (migration
`0015_app_settings.sql`), not in `dev.env` or `prd.env`. After a successful
update, the backend rebuilds the discovered provider registry from the effective
environment + database settings and reloads the image host override, so the new
keys/toggles/timing/endpoints apply immediately to subsequent lookups; a zero
`brickset_public_gap_ms` is rejected as `invalid_setting` before anything is
written. Because saved provider secrets are stored in the database, protect the
data volume and backups with the same care as the env files; see
[SECURITY.MD](SECURITY.MD).

`/api/healthz` answers `200 {"status":"ok"}` only after a real `SELECT 1`, and
`503 {"status":"degraded"}` otherwise, so it reports a broken database rather
than a live process. The image's `HEALTHCHECK` and the uptime check use it.

## The catalog (optional key, permanently cached)

No keys are required. Enter a set number and the app fills in the name, theme,
pieces, minifigs, release year, RRP, current market value — and downloads the set
picture. With `BRICKSET_API_KEY` and/or `REBRICKABLE_API_KEY` set, keyed catalog
APIs are preferred (Brickset API first, then Rebrickable API) and the public
Brickset page stays as the fallback.

```bash
# Examples use the production HTTPS port; trust the local CA from the TLS
# fallback, or pass --cacert ./lego-tracker-local-ca.crt to curl.
curl -s https://localhost:5001/api/catalog/status
# {"configured":true,"source":"Brickset","cached_sets":2,"cached_images":3,"cached_image_bytes":240707}
```

### Where the data comes from

The catalog uses one provider interface (`backend/src/integrations/`). Provider
folders are discovered at build time (`build.rs`) and identify themselves by
their own id and label, so swapping an integration needs no central provider
list or enum edit. Set facts try the Brickset API when `BRICKSET_API_KEY` / `BRICKSET_API_KEYS` is
set, then the Rebrickable API when `REBRICKABLE_API_KEY` is set, then the public
Brickset set page (`brickset.com/sets/10305-1`, parsed as a `<dl>` of
`<dt>`/`<dd>` pairs rather than as prose). Keys are optional; a missing or
failing API provider falls through rather than blocking the form. Multiple
Brickset keys form one round-robin pool: requests rotate across keys, and a key
answering `API limit exceeded` / HTTP 429 is parked for 60 minutes while the
next key answers; when every key is cooled down the provider reports
`catalog_rate_limited` until one is eligible again.

If the first catalog provider has facts but no retail price (for example the
Brickset API hit its quota and Rebrickable answered without an RRP), the
registry asks the remaining configured providers for a standalone RRP from the
public Brickset page and merges only that price into the answer. The same
standalone RRP fills a missing introduction price during a price rescan without
adding the public page's market figures to the mean. `POST
/api/catalog/refresh-existing` walks every live kit, reusing cached catalog pages
unless a cached page lacks an RRP the kit still needs, and updates set facts and
missing retail prices while preserving recorded retail prices and notes; it
returns `{"total","updated","unchanged","failed[]"}`. `POST
/api/kits/{id}/refresh-details` is the single-kit equivalent, always re-reading
the catalog for that owned kit and returning `{"changed","kit"}`.

Public scrapers are paced (750 ms between calls; the keyed API uses 100 ms) so
bulk imports do not burst the sites. A rate-limited image is not cached as
permanently missing; only confirmed image misses are remembered.

Set pictures come from whichever keyless CDN answers first, in this order:
Brickset, Rebrickable, BrickLink. Raw route keys are validated with
`images::normalize_image_key` before any URL or cache write; only authenticated
raster images are cached/served, and the image route requires a session.

### Caching, and why there is no expiry

**Everything is kept forever, and images are stored as bytes in SQLite** — not
hotlinked:

- A CDN can withdraw or rename an image. A collection maintained for years
  should not lose its pictures when that happens.
- The browser then loads pictures from our own origin: no third-party request,
  and it works with no network.
- One request per set and per image, ever, which is the polite way to use a free
  CDN.

A set's name, pieces and minifigs never change, and the price fields are
**explicitly a snapshot** — `fetched_at` records when they were read. So there is
no TTL, no background refresh, and no way for a cache miss to slow down a page
you have visited before. The only thing that spends a request on a known set is
the **Refresh** button.

A **missing** image is cached too (`missing = 1`). Some obscure or promo sets
have no picture; re-asking three CDNs on every page load would be slow and rude.

### Set numbers are normalised

Brickset identifies a set as `10305-1`; the trailing `-1` is the variant. A
collector types `10305`. Both forms matter: every image CDN returns **404 for the
bare number**, so the app appends `-1` when there is no explicit variant. `375-2`
is honoured as typed.

### Failure modes

| Code | Status | Meaning |
| --- | --- | --- |
| `set_not_found` | 404 | No such set. The site answers this with a 200 and an apology, which is detected explicitly |
| `catalog_rate_limited` | 429 | The catalog is throttling. Wait a minute; cached sets still work |
| `catalog_unreachable` | 502 | No outbound HTTPS. Cached sets still work; new ones must be typed by hand |
| `catalog_bad_response` | 502 | The page did not parse — a captcha or a layout change |
| `invalid_set_number` | 400 | Junk input. Rejected before any request is spent |

A failure never blocks the form: every field stays editable by hand.

### The price table

`GET /api/pricing` costs nothing to open: it is answered entirely from
`price_cache`, which only an explicit rescan writes. A set you have never rescanned
reads as "no price" rather than €0 — a zero would be a claim that it is worthless.

```bash
curl -s -b cookies.txt https://localhost:5001/api/pricing
# {"rows":[{"set_number":"10305","intro_cents":39999,"unopened_cents":36200,
#            "opened_cents":38700,
#            "sealed_sources":[{"source":"brickset","label":"Brickset","cents":36200}],
#            "opened_sources":[{"source":"brickset","label":"Brickset","cents":38700}],
#            "market_sources":["brickset"],"market_listings":null,...}],
#  "sources":[{"id":"brickset","label":"Brickset","primary":true,
#              "priced_sets":1},...],
#  "totals":{...},"stale_after_days":30}
```

Only two calls spend requests:

```bash
# one set — must be in your collection, and is normalised to 10305-1
curl -s -b cookies.txt -X POST https://localhost:5001/api/pricing/10305/refresh

# every set — concurrent (up to 12 in flight), with each provider's pacer still on
curl -s -b cookies.txt -X POST https://localhost:5001/api/pricing/refresh
# {"refreshed":57,"unpriced":3,"total":61,
#  "failed":[{"set_number":"75192","code":"price_not_found",
#             "message":"That set is not on this price source."}],
#  "refused":[{"id":"brickowl","label":"BrickOwl","sets":61}]}

# live progress of the caller's running full rescan (the Dashboard polls this)
curl -s -b cookies.txt https://localhost:5001/api/pricing/refresh-status
# {"running":true,"total":61,"completed":12,"refreshed":10,"unpriced":1,
#  "failed":1,"current_set":"10305",
#  "active_sets":[{"set_number":"10305","name":"Lion Knights' Castle"}],
#  "sources":[{"id":"brickowl-api","label":"BrickOwl","active":2,"queried":12},...]}

# retained price history for one owned set (newest first)
curl -s -b cookies.txt https://localhost:5001/api/kits/30/prices
# {"kit_id":30,"set_number":"10305","history":[{"fetched_at":"...",
#  "unopened_cents":37000,"opened_cents":39500,...},...]}
```

Every rescan that obtains a market figure appends the quote to `price_history`;
an empty rescan does not overwrite the latest known `price_cache` quote. Each
history point keeps the per-condition values and source labels at read time so
older prices remain inspectable on the kit page.

`refresh-status` is owner-scoped and costs no request. `active_sets` lists the
sets currently in flight with their set number and title, and `sources` lists
every API queried so far with how many lookups are active and how many have been
queried. When no scan is running for that owner it answers `{"running":false,"total":0,"completed":0,"refreshed":0,
"unpriced":0,"failed":0,"current_set":null,"active_sets":[],"sources":[]}`; after
completion, errors or drop the permit's progress is removed.

The counts mean different things and are reported separately, because collapsing
them is how a screen claims a total its rows do not support:

| Field | Meaning |
| --- | --- |
| `refreshed` | now carries a market figure — at least one source answered |
| `unpriced` | read without error, but **no** source had a price |
| `failed[]` | the page could not be read |
| `refused[]` | a source answered with an error for `sets` of them, so the mean covers fewer figures than usual |

`refused[]` is the one worth watching: a blocked source is otherwise invisible,
because it contributes nothing to the mean and the row simply names one source
fewer. In this workspace it normally lists BrickOwl, which 403s the app's client.

**Budget the time, not just the requests.** A full rescan runs up to 12 sets in
flight, but each public provider still paces its own requests (750 ms), so 60
sets takes roughly 45–60 seconds. The SPA gives it a two-minute budget instead of
the shared 30 s request timeout, which is why `requestWithTimeout` exists in
`frontend/src/lib/api.ts`. A very large collection is better served by rescanning
the stale rows individually.

Failure codes are the price sources' own (`price_not_found`, `price_rate_limited`,
`price_unavailable`, `price_unreachable`, `price_bad_response`, `price_no_slug`),
plus `kit_not_found` when the set is not in your collection. In a full rescan they arrive in `failed[]`
with the run still finishing, rather than aborting it. A single-set refresh also
returns `refused_sources` on the row, naming any source that refused so a narrowed
mean is visible. Starting a second full rescan for the same owner while one is
running answers `409 rescan_in_progress`.

Copy dates (`purchase_date`, `sold_at`) accept `YYYY-MM-DD` or RFC-3339; invalid
values are rejected as `invalid_purchase_date` / `invalid_sold_at`. Expired
sessions are purged at boot and periodically afterwards (every 6 hours), so a
long-running server does not accumulate dead rows.

### Where the prices come from

Price sources are tried in priority order: keyed providers first, public pages
as fallbacks. With `BRICKOWL_API_KEY` set, BrickOwl's official API supplies the
market figure and public pages are not queried while it answers. With
`BRICKSET_API_KEY` set, the Brickset API supplies the launch RRP (there are no
current New/Used values in that API) and replaces the public Brickset price
fallback. Without a keyed figure, every configured public source is asked and
the figure shown is the **mean** of what they say. Brickset's public page, and
BrickOwl's public catalog page when unkeyed, are the keyless fallbacks. No
account or seller registration is needed for those. BrickLink's public page is
never asked for prices; with all four `BRICKLINK_*` OAuth credentials set, the
official BrickLink API adds its EUR sold price-guide averages for New/Used.

| Priority | Source | Sealed | Opened | Introduction |
| --- | --- | --- | --- | --- |
| Keyed | BrickOwl API (when keyed) | cheapest `New (Sealed)` lot | cheapest `New (Complete)` lot | — |
| Keyed | Brickset API (when keyed) | — | — | `LEGOCom` RRP |
| Keyed | BrickLink API (when OAuth credentials set) | sold guide New avg | sold guide Used avg | — |
| Public fallback | Brickset | `Current value` → `New` | `Current value` → `Used` | `RRP`, else the retail price on your kit |
| Public fallback (no key) | BrickOwl | cheapest `New (Sealed)` lot | cheapest `New (Complete)` lot | — |

With `BRICKOWL_API_KEY` set, BrickOwl's keyed provider
(`catalog/id_lookup` then `catalog/availability`) wins when it has a market
figure. BrickOwl's coarse `con` is only `new`/`used`, so the keyed parser reads
the set condition from `lot_condition` (`news`, `newc`, ...). The API does not
convert currencies, so non-EUR lots are ignored. If availability has no EUR lot
for a condition, the provider falls back to `catalog/price_history`
(`current_average_new/used`, GBP) and converts with the ECB daily GBP/EUR
reference XML; that rate is cached for six hours. The country code only filters
availability shipping destination and does not change price_history currency.
The key needs BrickOwl catalog access — a key rejected for catalogue access is
reported as a refused source.

With `BRICKSET_API_KEY` set, the keyed Brickset API contributes the set's
introduction price from `LEGOCom` RRP and the public Brickset page stops acting
as a price source. The Brickset API response has no current New/Used market
values; those come from the keyed BrickOwl API. When a kit has no recorded
retail price and keyed providers leave the introduction price missing, the
public Brickset page is asked for its standalone RRP only — its New/Used figures
are not added to the mean. Public Brickset is keyless fallback only when
`BRICKSET_API_KEY` is unset.

With all four `BRICKLINK_CONSUMER_KEY` / `BRICKLINK_CONSUMER_SECRET` /
`BRICKLINK_TOKEN_VALUE` / `BRICKLINK_TOKEN_SECRET` variables set, the optional
official BrickLink API provider supplies New and Used price-guide averages in
EUR (`/items/SET/{set}/price`, sold guide) and is asked alongside the other
keyed price providers. Without those credentials it is unconfigured and no
BrickLink public page is queried for prices.

Brickset's public page can answer `429`. That provider then enters a 15-minute
cooldown: later catalog/price lookups fail fast as `catalog_rate_limited` /
`price_rate_limited` instead of spending more requests against the wall, while
BrickOwl's keyed API can still price the set. To enable the public Brickset page
even with `BRICKSET_API_KEY` set, opt in with `BRICKSET_PUBLIC_PRICES=true`; it
is only asked for conditions missing from keyed sources, paced at 3000 ms
(`BRICKSET_PUBLIC_GAP_MS`), and still reports refusals rather than evading the
site's limits.

Measured on the live keyless public pages, which is why the fallback order is
what it is:

| Source | Result |
| --- | --- |
| Brickset `/sets/10305-1` | 200, RRP + New + Used, but rate-limits bursts with HTTP 429. Used only as a public fallback |
| BrickOwl `/catalog/lego-<slug>-set-10305` | Public page: `curl` gets 200 with real euro prices per lot (needs the **bare** set number — `…-set-10305-1` is a 404), but the app's own client gets **403** every time. With `BRICKOWL_API_KEY` set the keyed API replaces this page |

BrickLink's public catalog page carries no server-rendered prices — they arrive
by authenticated AJAX — so the public page is not a price source and remains
images only; prices for BrickLink require its official OAuth API if configured.

BrickOwl's public-page 403 is TLS-fingerprint / WAF bot filtering, not rate
limiting: the same URL from `curl` succeeds seconds later, with the same headers
and the same load. The client is deliberately **not** tuned to mimic a browser
fingerprint — defeating a bot wall is evasion, and this app reads public pages
politely instead. Without `BRICKOWL_API_KEY` the consequence is honest and
visible: BrickOwl contributes nothing, so the mean is Brickset's figure alone,
and `refused` in the rescan report names BrickOwl and how many sets it refused.

So a source with no figure contributes nothing to the mean, and the row names only
the sources that did. The **introduction price is never averaged** — it is a fact,
so the first source that publishes one wins. When BrickOwl's public page changes,
`price_probe` is how you find out:

```bash
cd backend
cargo run --release --example price_probe -- 10305 "Lion Knights' Castle"
# mean: sealed=Some(35900) opened=Some(38800) intro=Some(39999)
#   sealed figures: Brickset=35900
#   opened figures: Brickset=38800
# Brickset:  sealed=Some(35900) opened=Some(38800) intro=Some(39999) market=true
# BrickOwl:  sealed=None     opened=None     market=false   (refused: 403)
```

When BrickOwl does answer — running the probe from a machine whose TLS stack it
accepts — the same command shows both figures and the mean between them:

```
# mean: sealed=Some(40542) opened=Some(38980) intro=Some(39999)
#   sealed figures: Brickset=35900 BrickOwl=45183
#   opened figures: Brickset=38800 BrickOwl=39159
```

That is what the app would show if the source were reachable: the mean, not a
preference. The failure mode is a narrower mean, never a wrong one.

Because the sources differ, **every figure carries its provenance per condition**:
`sealed_sources` and `opened_sources` hold each source's own number, and the
response carries the whole chain in `sources` with `priced_sets` per source. The
figures are a snapshot taken when the pages were read — `fetched_at` on each row,
flagged `is_stale` after 30 days — so treat them as "the last quote", not a live
feed.

### The headline figures

These are the `GET /api/pricing` API totals; the Dashboard cards use
`/api/stats` so they match Collection worth and Paid. The API totals give
sealed, opened and **sealed + opened**, each with a signed signal and a signed
whole percentage against the same boxes at introduction. Each condition
multiplies by its **own** box count, so a set held both ways is one box in each
figure rather than two in both:

```json
"totals": {
  "copies": 16, "sealed_boxes": 8, "opened_boxes": 8,
  "sealed_boxes_priced": 7, "opened_boxes_priced": 7,
  "unopened_cents": 280100, "unopened_gain_cents": 12107,  "unopened_gain_pct": 5,
  "opened_cents":   179400, "opened_gain_cents": -88593, "opened_gain_pct": -33,
  "combined_cents": 459500, "combined_gain_cents": -76486, "combined_gain_pct": -14,
  "combined_intro_cents": 535986,
  "sealed_sources": [{"id":"brickset","label":"Brickset","sets":7}],
  "opened_sources": [...]
}
```

Those figures reconcile: `sealed_boxes + opened_boxes == copies`,
`combined_cents == unopened_cents + opened_cents`, and
`combined_gain_cents == unopened_gain_cents + opened_gain_cents`. Each percentage
divides its gain by the introduction price of the same boxes — 12,107 / 267,993 =
5%, −88,593 / 267,993 = −33%, −76,486 / 535,986 = −14%.

`combined_intro_cents` is the introduction price of the boxes the two market
figures cover — the same denominator the combined percentage divides by — so the
base printed on the card and the percentage beside it describe one set of boxes.
`sealed_boxes_priced` / `opened_boxes_priced` say how many of the owned boxes the
figure actually covers, which is what the cards caption: a figure covering four of
eight boxes must not be captioned as if it covered all eight.
A percentage is `null` when there is no introduction price to divide by, and the
euro amount is always reported beside it: `0%` never stands alone as the only
claim about a set that moved.

If the sealed and opened totals are both an exact multiple of the collection's box
count, a per-condition count is being ignored and every figure is inflated.

## Dependency updates (Renovate)

Renovate opens a PR for every outdated dependency, and a **Dependency Dashboard**
issue tracks what is pending. The config is [`renovate.json`](../renovate.json).

```bash
# validate a config change before pushing it
docker run --rm -v "$PWD:/repo" -w /repo \
  ghcr.io/renovatebot/renovate:45 renovate-config-validator
```

### Hosted GitHub App

Renovate runs as the hosted GitHub App on this public repository, so there is
no self-hosted workflow or `RENOVATE_TOKEN` secret to maintain. The app reads
[`renovate.json`](../renovate.json); its schedule, Dependency Dashboard and PR
grouping are configured there. The first run creates the Dependency Dashboard
issue; approve toolchain minor/major bumps there when needed.

### What it will and will not do

- **Nothing is automerged.** CI (`.github/workflows/ci.yml`) runs lint, tests
  and the frontend build on every pull request, but every dependency PR is still
  reviewed and merged by hand: `renovate.json` sets no `automerge` rules. Merge
  a PR only after its CI run is green (or after running `make test` and
  `make lint` locally).
- **Toolchain minor and major bumps need a click** on the dashboard first
  (`dependencyDashboardApproval`): the Rust and Node minor versions change what
  the code is compiled by and what ships in the image.
- **Grouped**: Svelte + Vite, Tailwind + PostCSS, the Rust toolchain, Node, and
  sqlx with its bundled SQLite. Dependencies that break each other when they
  disagree should be reviewed together.
- **Security fixes** ignore the schedule and skip the approval gate, and the npm
  release-age guard is waived for them on purpose.
- Actions are pinned to full commit SHAs (`helpers:pinGitHubActionDigests`), which
  is why the `uses:` lines carry a `# vX.Y.Z` comment.

### Dependency advisories

The two advisories that predated Renovate are cleared:

| Crate | Issue | Status |
| --- | --- | --- |
| `libsqlite3-sys` 0.40.0 | CVE-2026-119375, uninitialised page-cache memory with a mismatched `-wal` | Fixed — sqlx 0.9.1 + bundled SQLite ≥ 3.54 |
| `rsa` | Marvin attack (timing) | Removed — sqlx 0.9 makes MySQL RSA optional, so it is no longer in the lockfile |

sqlx 0.9 requires Rust 1.94; the build images, CI and `Cargo.toml` `rust-version`
move together, and `sqlx` plus its bundled SQLite stay grouped in Renovate.

## Strix SARIF tracking

`.github/workflows/strix.yml` is an optional manual (`workflow_dispatch`) and
weekly (Monday 04:23 UTC) Strix security scan. It runs Strix headless against
`./`, filters its SARIF report to actionable results, and uploads that file to
GitHub Code Scanning with `github/codeql-action/upload-sarif`. Raw run output
stays under the gitignored `strix_runs/` directory and is never uploaded or
committed.

Configure these repository secrets under **Settings → Secrets and variables →
Actions** (or `gh secret set <name>`):

| Secret | Required | Value |
| --- | --- | --- |
| `STRIX_LLM` | yes | LiteLLM model id, e.g. `openrouter/z-ai/glm-5.3` or `vercel_ai_gateway/zai/glm-5.3` |
| `LLM_API_KEY` | yes | API key for that provider |
| `LLM_API_BASE` | no | Custom OpenAI-compatible base URL (local/gateway models) |

The workflow fails with a clear message before scanning if `STRIX_LLM` or
`LLM_API_KEY` is missing; secrets are passed only as step environment variables
and are never written to files or logged. Strix requires Docker, which the
hosted `ubuntu-latest` runner provides; the first run pulls the Strix sandbox
image. The job runs a full scan (`--scope-mode full`), defaults to `quick` mode
and a `10` USD `--max-budget`, and lets both be chosen when dispatched manually.
Telemetry is disabled (`STRIX_TELEMETRY=0`).

Strix exits `2` when it writes findings; the workflow treats that as a
successful scan so the SARIF upload still runs, while exit `1` (setup/fatal
errors) fails the job. `scripts/filter_strix_sarif.py` keeps every
`runs[].results[]` whose `level` is not `"none"` (dropping coverage/pass entries
such as `kind: "pass"` and `kind: "notApplicable"`); the filtered document keeps
its rules and metadata. Action references are pinned to full commit SHAs, and
the Strix binary is pinned to version 1.8.1 with a verified SHA-256 digest —
bump the version and digest together.

Run the same scan locally (commit or stash first: Strix mounts a local target
writable). `strix_runs/` is gitignored, so never commit it:

```bash
export STRIX_LLM="openrouter/z-ai/glm-5.3"
export LLM_API_KEY="..."
strix -n --target ./ --scope-mode full --scan-mode quick --max-budget 10
python3 scripts/filter_strix_sarif.py \
  strix_runs/<run-name>/findings.sarif strix_runs/findings-actionable.sarif
```

## Importing a list

A haul, wish list or spreadsheet column is one paste. **Import sets** on the
Collection screen accepts set numbers separated by commas, semicolons, spaces
or newlines:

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

## Export to Excel

`GET /api/export.xlsx` returns the whole collection as one `.xlsx` workbook,
behind the same session cookie as every other read:

```bash
curl -s -b cookies.txt -OJ https://localhost:5001/api/export.xlsx
# saved as lego-collection-2026-12-06.xlsx
```

Three sheets: **Summary** (the dashboard totals), **Sets** (every set you have
listed, including ones with no copy), **Copies** (every box, sold ones included
and flagged).

Three things worth knowing before you open it:

- The Summary totals are **values, not formulas**, and cover live (unsold) copies
  only — the same rule as the dashboard. Sorting or editing the other sheets does
  not change them, and they cannot drift from the app.
- Sold copies are exported rather than hidden, dimmed and marked `Sold`, so the
  Copies sheet is a complete ledger. They are excluded from the worth.
- Money arrives as real numbers with a € currency format, so you can sum a column
  in Excel. It is not text.

Nothing is cached: each request rebuilds the workbook from the database, so the
file always matches what the app shows at that moment.

## Migrations

Plain SQL in `backend/migrations/`, embedded in the binary, applied on boot
before the server binds. They are tracked in SQLite's `_sqlx_migrations` table, so
each runs once. A failing migration aborts startup with the error in the log
rather than serving against a half-migrated database.

Never edit a migration that has shipped — it is already applied somewhere.
Append a new numbered file.

## Upgrades

Migrations live in `backend/migrations/`, are embedded in the binary, and run
automatically on boot before the server binds. A failing migration aborts
startup with the error in the log. There are no down migrations, so rolling back
across a schema change requires restoring the pre-upgrade backup with the older
image.

Pre-upgrade checklist:

- [ ] Read `CHANGELOG.md` / the release notes and list any new files in
      `backend/migrations/`.
- [ ] Take a **fresh backup immediately before the upgrade**, while the old
      version is running (`.backup` is safe while serving). Verify the file is
      non-empty, run `PRAGMA integrity_check;` against it (expect `ok`), record
      the path/timestamp, and copy it off-host. Backups contain saved provider
      secrets, so protect them like `prd.env`.
- [ ] Confirm the latest backup restores successfully in the restore drill
      below. Run a drill **quarterly** and **before any upgrade that adds a
      migration**; never run migrations against an unverified backup.
- [ ] Note the current image tag/digest so you can start the previous image if
      rollback is needed; keep the current `prd.env` and the pre-upgrade backup.
- [ ] Pull/build and start the new image. Migrations run on boot; watch
      `make prod-logs` (or the container logs) for `migrations failed` or startup
      errors before considering the upgrade complete.
- [ ] Verify `GET /api/healthz` returns `200 {"status":"ok"}`, log in, and check
      `GET /api/stats` and a kit page against the backup snapshot. If anything
      fails, stop the stack, restore the pre-upgrade backup using the Restore
      steps, and start the previous image.
- [ ] Keep the pre-upgrade backup until the new version has run cleanly (for
      example one week).

## Backups

The database is one file on the `lego-tracker-data` volume. `sqlite3 .backup` is
safe against a running server (it takes a consistent snapshot rather than copying
a file mid-write):

```bash
make server-backup      # prod stack → ./backups/lego-<timestamp>.db (mode 0600)
make db-backup          # dev stack  → ./backups/lego-<timestamp>.db
```

`make server-backup` runs `sqlite3 .backup` inside the running `web` container,
copies the snapshot out with `docker compose cp`, removes the temporary snapshot
from the container, and restricts the host file to mode `0600`.

A cron entry is enough to schedule it:

```cron
15 3 * * *  cd /opt/lego-tracker && make server-backup >> /var/log/lego-backup.log 2>&1
```

### Off-host copies

A backup left only on the deploy host dies with that host. Copy new snapshots
off-host on a schedule, for example with `rsync` over SSH to a restricted backup
host or with an encrypted tool such as restic/borg, and keep rotation/retention:

```cron
30 3 * * *  rsync -a --delete /opt/lego-tracker/backups/ backup@backup-host:/srv/lego-tracker/
```

The database contains password hashes, live session digests and saved provider
secrets in `app_settings`, so treat every snapshot as secret-bearing: keep mode
`0600`, encrypt backups at rest and in transit, and do not copy them to a shared
or public location. Perform a restore drill before relying on the schedule and
before upgrades.

WAL mode means `/data` also holds `lego.db-wal` and `lego.db-shm`. Copying only
the `.db` file can lose recent commits — always back up through `.backup`, or
`VACUUM INTO`, never `cp`.

## Restore

Restore a snapshot from `./backups/` (created by `make server-backup` or
`make db-backup`). The target stops `web`, replaces the database in the
`lego-tracker-data` volume, removes the stale WAL/SHM sidecars, restores the
ownership expected by uid 10001, and starts `web` again:

```bash
make server-restore BACKUP=backups/lego-20260101-031500.db
```

Or do the same by hand:

```bash
make prod-down
docker run --rm -v lego-tracker-data:/data -v "$PWD/backups":/backups:ro \
  debian:bookworm-slim sh -c 'rm -f /data/lego.db* && cp /backups/lego-20260101-031500.db /data/lego.db && chown 10001:10001 /data/lego.db'
make prod-up
```

Remove the `-wal`/`-shm` files with the database: a stale WAL applied to a
restored file is worse than no restore. Take a fresh backup immediately before a
restore drill or an upgrade, and check `/api/healthz` (through HTTPS) afterwards.

### Restore drill

Never test a restore by overwriting production. Run the drill into a scratch
Docker volume and loopback port, and compare the restored totals with the
backup you expect to be current. It needs the runtime image (which includes
`sqlite3`) and works on a host without Rust/Node:

```bash
IMAGE=ghcr.io/someniak/lego-tracker:latest    # or lego-tracker:dev from make build-image
BACKUP_FILE=lego-2026-01-01.db                 # a file in ./backups

docker volume create lego-restore-drill
docker run --rm --entrypoint sh \
  -v lego-restore-drill:/data -v "$PWD/backups:/backups:ro" "$IMAGE" -c \
  "set -e; rm -f /data/lego.db*; cp /backups/$BACKUP_FILE /data/lego.db; chown 10001:10001 /data/lego.db; sqlite3 /data/lego.db 'PRAGMA integrity_check;'"

# Local HTTP drill only: keep the port on loopback and override COOKIE_SECURE.
docker run --rm -d --name lego-restore-drill -p 127.0.0.1:5099:8000 \
  -e COOKIE_SECURE=false -v lego-restore-drill:/data "$IMAGE"
curl -fsS --retry 10 --retry-delay 1 http://127.0.0.1:5099/api/healthz

# Log in with the owner password for that backup snapshot and inspect totals.
read -rp "Restore-drill owner email: " DRILL_EMAIL
read -rsp "Restore-drill owner password: " DRILL_PASSWORD; echo
curl -fsS -c /tmp/lego-drill.cookies -H 'content-type: application/json' \
  -d "{\"email\":\"$DRILL_EMAIL\",\"password\":\"$DRILL_PASSWORD\"}" \
  http://127.0.0.1:5099/api/auth/login >/dev/null
curl -fsS -b /tmp/lego-drill.cookies http://127.0.0.1:5099/api/stats
unset DRILL_PASSWORD

docker rm -f lego-restore-drill
docker volume rm lego-restore-drill
rm -f /tmp/lego-drill.cookies
```

The drill passes when `PRAGMA integrity_check` prints `ok`, `/api/healthz`
answers `ok`, the restored account logs in, and `/api/stats` matches the backup
date. Record the date/result in your ops notes and clean up the scratch volume.
Do not expose the drill port off the host.

## Logs and troubleshooting

```bash
make prod-logs                    # follow
make dev-logs
```

Both prod services use Docker `json-file` logging with rotation (`max-size:
10m`, `max-file: 3`) so container logs cannot grow without bound.

| Symptom | Cause |
| --- | --- |
| Startup exits with `BOOTSTRAP_PASSWORD is still the example placeholder` | Replace the placeholder in `prd.env` with a real secret (`openssl rand -base64 24`). |
| Browser certificate warning in prod | Fallback local CA is not trusted yet: export `root.crt` and trust it, or configure `ACME_DOMAIN` / an explicit certificate. |
| Login succeeds but the next request is 401 | `COOKIE_SECURE=true` over plain HTTP — the browser drops the cookie. In prod use the Caddy HTTPS port (`WEB_PORT`); set `COOKIE_SECURE=false` only for local HTTP dev. |
| `502` from Caddy / healthcheck failing | `web` is still starting, unhealthy, or stopped. Check `make prod-logs`; the app must answer `/api/healthz` before Caddy starts. |
| `503 The frontend has not been built yet` | `STATIC_DIR` is wrong or `dist/` is missing from the image. |
| `registration is closed` | Expected: the instance already has its account. Use the existing one. |
| Healthcheck fails, logs show `migrations failed` | The database file is corrupt or from a newer schema. Restore a backup. |
| `429 catalog_rate_limited` | The catalog is throttling lookups. Wait a minute; cached sets are unaffected. |
| `502 catalog_bad_response` | The catalog page changed shape. The parser in `backend/src/integrations/brickset/public/parse.rs` needs updating. |
| An image renders as a broken icon | The set has no picture. The miss is cached, so it will not be retried. |
