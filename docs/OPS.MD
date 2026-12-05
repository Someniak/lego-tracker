# Operations

## Deploy

The image is built once and pulled; the host never compiles anything.

```bash
cp prd.env.example prd.env      # set BOOTSTRAP_PASSWORD and WEB_PORT
make build-image                # or let CI build and push to GHCR
make prod-up
```

The container runs as uid 10001 and listens on 8000. `WEB_PORT` publishes it on
the host (default 5001).

## Environment

| Variable | Default | Notes |
| --- | --- | --- |
| `DATABASE_URL` | `sqlite://data/lego.db` | Container uses `sqlite:///data/lego.db` on the volume |
| `BIND_ADDR` | `0.0.0.0:8000` | |
| `STATIC_DIR` | `../frontend/dist` | Where the built SPA lives |
| `SESSION_COOKIE_NAME` | `lego_session` | |
| `COOKIE_SECURE` | `false` | **Must be `true` in production** |
| `SESSION_TTL_SECS` | `2592000` (30 days) | |
| `BOOTSTRAP_EMAIL` / `BOOTSTRAP_PASSWORD` / `BOOTSTRAP_NAME` | unset | Creates the first account **once**, only when `users` is empty |
| `BRICKLINK_CONSUMER_KEY` / `BRICKLINK_CONSUMER_SECRET` / `BRICKLINK_TOKEN_VALUE` / `BRICKLINK_TOKEN_SECRET` | unset | BrickLink catalog lookup. All four required; a partial set counts as unset |
| `BRICKLINK_BASE_URL` | `https://api.bricklink.com/api/store/v1` | Only for pointing at a staging/fake server. Do not set in production |
| `RUST_LOG` | `info` | |

`/api/healthz` answers `{"status":"ok"}` only after a real `SELECT 1`, so it
reports a broken database rather than a live process. The image's `HEALTHCHECK`
uses it.

## BrickLink catalog

Optional. When the four credentials are set, the kit form offers **Fetch from
BrickLink** and fills in the name, theme, piece count, minifig count and release
year from the catalog, plus the parts breakdown. When they are unset the app is
unaffected: `/api/catalog/status` reports `configured: false`, the button is
hidden, and every field stays manual. The server never fails to boot over this.

```bash
# 1. Register a consumer: https://www.bricklink.com/v2/api/register_consumer.page
#    -> BRICKLINK_CONSUMER_KEY, BRICKLINK_CONSUMER_SECRET
# 2. Generate a token for your own account from the same page
#    -> BRICKLINK_TOKEN_VALUE, BRICKLINK_TOKEN_SECRET
# 3. Put all four in prd.env and restart. Confirm with:
curl -s http://localhost:5001/api/catalog/status
# {"configured":true,"source":"BrickLink"}
```

Three operational consequences worth knowing:

- **Rate limits are per day, and we cache.** Every uncached lookup costs two
  requests (the item and its subset listing). Answers are cached in the
  `bricklink_cache` table for 30 days, so re-adding a set you already looked up
  costs nothing. The UI badges a cache-served answer as `(from cache)`, and
  **Refresh** on a result is the only thing that deliberately spends a request.
- **A rejected lookup is a 502, never a 401.** If BrickLink rejects *our*
  credentials, the app answers `502 bricklink_bad_oauth_request` rather than
  passing the 401 through, because the browser would read that as "your session
  expired" and log the collector out for no reason.
- **It degrades rather than blocks.** BrickLink being down returns
  `502 bricklink_unreachable` and the form still works by hand.

BrickLink is only asked for catalog facts. What the collection is worth stays
ours: importing never overwrites the retail price or notes you typed.

## Migrations

Plain SQL in `backend/migrations/`, embedded in the binary, applied on boot
before the server binds. They are tracked in SQLite's `_sqlx_migrations` table, so
each runs once. A failing migration aborts startup with the error in the log
rather than serving against a half-migrated database.

Never edit a migration that has shipped — it is already applied somewhere.
Append a new numbered file.

## Backups

The database is one file on the `lego-tracker-data` volume. `sqlite3 .backup` is
safe against a running server (it takes a consistent snapshot rather than copying
a file mid-write):

```bash
make db-backup          # dev stack → ./backups/lego-<timestamp>.db
```

For production, from the deploy host:

```bash
docker compose --env-file prd.env -f docker/docker-compose.prod.yml \
  exec -T web sh -c 'sqlite3 /data/lego.db ".backup /data/snapshot.db"'
docker cp "$(docker compose ps -q web)":/data/snapshot.db \
  "./backups/lego-$(date +%Y%m%d).db"
```

A cron entry is enough:

```cron
15 3 * * *  cd /opt/lego-tracker && make server-backup >> /var/log/lego-backup.log 2>&1
```

WAL mode means `/data` also holds `lego.db-wal` and `lego.db-shm`. Copying only
the `.db` file can lose recent commits — always back up through `.backup`, or
`VACUUM INTO`, never `cp`.

## Restore

```bash
make prod-down
docker run --rm -v lego-tracker-data:/data -v "$PWD/backups":/backups \
  debian:bookworm-slim sh -c 'rm -f /data/lego.db* && cp /backups/lego-2026-01-01.db /data/lego.db && chown 10001:10001 /data/lego.db'
make prod-up
```

Remove the `-wal`/`-shm` files with the database: a stale WAL applied to a
restored file is worse than no restore.

## Logs and troubleshooting

```bash
make prod-logs                    # follow
make dev-logs
```

| Symptom | Cause |
| --- | --- |
| Login succeeds but the next request is 401 | `COOKIE_SECURE=true` over plain HTTP — the browser drops the cookie. Set it `false` only for local HTTP. |
| `503 The frontend has not been built yet` | `STATIC_DIR` is wrong or `dist/` is missing from the image. |
| `registration is closed` | Expected: the instance already has its account. Use the existing one. |
| Healthcheck fails, logs show `migrations failed` | The database file is corrupt or from a newer schema. Restore a backup. |
| `502 bricklink_bad_oauth_request` | The four BrickLink credentials are wrong or revoked. Check the consumer/token pairing. |
| `502 bricklink_invalid_uri` | BrickLink does not serve that route. The API changed; see `backend/src/bricklink.rs`. |
| `502 bricklink_unreachable` | No outbound HTTPS from the container. Manual entry still works. |
| `bricklink_too_many_requests…` | Daily request budget spent. Wait, or rely on the cache. |
