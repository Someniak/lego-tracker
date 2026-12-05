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
| `RUST_LOG` | `info` | |

`/api/healthz` answers `{"status":"ok"}` only after a real `SELECT 1`, so it
reports a broken database rather than a live process. The image's `HEALTHCHECK`
uses it.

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
