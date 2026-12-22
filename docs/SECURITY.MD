# Security

## Sessions

- Passwords are hashed with **Argon2id** (default parameters) and a per-password
  random salt. Verification is constant-time. Passwords must be 8–128 Unicode
  characters (both bounds count characters, not bytes).
- The session cookie carries a 256-bit random token. The database stores only
  `sha256(token)`, so a database read — a backup, a stray log, a support dump —
  cannot be replayed as a live session.
- Expiry is stored as epoch seconds and compared as an integer. Comparing RFC-3339
  strings would be a lexicographic accident that happens to work until a timezone
  offset appears.
- The cookie is `HttpOnly` and `SameSite=Lax`. `Secure` is controlled by
  `COOKIE_SECURE` and **must be `true` in production** — see the note below.
- Logout deletes the row server-side, so a captured cookie stops working
  immediately rather than at the next expiry. This is covered by a test.
- Changing the password (`POST /api/auth/password`) requires an authenticated
  `CurrentUser` and re-verifies the current password through the same offloaded
  Argon2id path and per-email login throttle. The new password must pass the
  character-based policy and differ from the current one (`password_reused`).
  The hash update and revocation of **every** session for the account happen in
  one transaction, and the response issues a fresh session cookie for the
  caller, so stolen or other-device cookies stop working immediately. There is
  no email-based password reset by design; the owner changes the password from
  Settings while logged in.

## Why `COOKIE_SECURE` matters

`Secure` is off by default so `cargo run` works over plain HTTP on localhost. A
deployed instance that leaves it off sends the session cookie in the clear, and
anyone on the path can steal the session. `prd.env.example` sets it `true`; if you
copy that file you are already correct.

Production (`docker/docker-compose.prod.yml`) terminates TLS in a Caddy reverse
proxy and does not publish the app's HTTP port; the proxy sends HSTS and an
optional HTTP port only redirects to HTTPS. The default fallback uses Caddy's
persistent local CA and a self-signed server certificate; clients must trust the
exported root (or configure ACME/explicit certificates) rather than clicking
through a warning or disabling verification. Do not expose the container's port
8000 or terminate TLS with an unencrypted hop from an untrusted network. The
Caddy data volume holds certificate/CA private keys and must be protected like
`prd.env`.

## HTTP headers and request guards

Every response — SPA documents, static assets, API JSON, errors and cached
images — carries a Content-Security-Policy (`default-src 'self'`,
`script-src 'self'`, `frame-ancestors 'none'`, `object-src 'none'`,
`base-uri 'self'`, `form-action 'self'`), `X-Content-Type-Options: nosniff`,
`Referrer-Policy: same-origin`, `Cross-Origin-Opener-Policy: same-origin` and
`X-Frame-Options: DENY`. HSTS is emitted by the TLS reverse proxy in production
(see `docs/OPS.MD`).

Routes whose GET can spend an outbound request or write permanent cache rows
(`/api/catalog/set/{number}`, `/api/catalog/set/{number}/refresh`, the legacy
`?refresh=true` GET and `/api/catalog/image/{kind}/{key}`) are guarded by a
same-origin check: cross-site `Sec-Fetch-Site` values and mismatched `Origin` or
`Referer` are rejected with `403 cross_site_request` before any fetch or cache
write. The SPA refreshes through `POST /api/catalog/set/{number}/refresh`; the
legacy GET stays available only for same-origin callers. Non-browser API clients
that send none of those headers are still accepted.

## Ownership

Every collection query filters on `owner_id`, taken from the session by the
`CurrentUser` extractor. No handler accepts an owner id from the request body or
a query parameter, so there is no parameter to tamper with. Reading, updating or
deleting another collector's kit by guessing its id returns **404**, not 403 —
the row is not merely forbidden, it does not exist from that session's point of
view. `tests/api.rs` covers read, delete, and cross-owner copy creation.

## Single-account instances

Registration answers 403 once any account exists. On a personal instance a second
account would be a second, invisible collection; the honest answer is "no". The
first-account insert is conditional in SQL (`WHERE NOT EXISTS (SELECT 1 FROM
users)`), so concurrent registration requests cannot both create an account.
The first account is created from `BOOTSTRAP_EMAIL`/`BOOTSTRAP_PASSWORD` or the
in-app form, whichever comes first, and the bootstrap is a no-op on every later
boot — a restart never resurrects a deleted account or resets a changed password.
The example placeholder password from `prd.env.example`
(`change-me-to-something-long-and-random`) is rejected at startup before an
account can be created; the dev default `bricks-bricks` remains valid for local
development. Create the owner account before exposing a fresh production
instance, or the first anonymous visitor could register it.
Passwords must be 8–128 characters (character count, not bytes) before Argon2
hashes them, including on registration, login, bootstrap and password change, and
all account paths normalize email addresses through the same function used by the
login throttle.

## Login enumeration

Login returns one message for both "no such account" and "wrong password", and
runs a dummy Argon2 verification when the account is missing so the two paths take
comparable time. An unauthenticated caller learns nothing about which addresses
exist.

Both verifications are **offloaded with `spawn_blocking`**, and so is the hash on
registration. This matters twice over: an inline Argon2 call parks a tokio worker
for the whole verification, and if only the real branch were offloaded the dummy
branch would become the cheap one — reintroducing exactly the timing difference it
exists to remove. `services/accounts.rs::offload` is the single place that
boundary is defined, so there is no path left that can forget it.

Measured on the release build with 8 concurrent logins and a health check running
alongside:

| | health-check p50 | checks served during the burst |
| --- | --- | --- |
| Hash inline (before) | 131.5 ms — **219× the 0.6 ms baseline** | 4 |
| Hash offloaded (after) | 1.3 ms — 2× baseline | 34 |

The remaining 2× is honest: the verifies still compete for CPU on a small host,
but requests are no longer *queued behind* them. The worst single check in the
fixed build was 90 ms, one scheduler slice during a verify, against a burst that
otherwise stayed at 1.3 ms.

`tests/api.rs::login_does_not_stall_the_runtime_while_it_hashes` guards this by
running the burst on a single-worker runtime and requiring health checks to keep
flowing. It calibrates against one verify rather than a fixed threshold, because
the KDF costs ~100 ms in a release build and several seconds in debug.

## Login throttling

Failed logins are counted per normalised email in an in-memory limiter
(`state::LoginLimiter`): five failures in five minutes produce `429
too_many_attempts` before Argon2 runs, so repeated guesses cannot burn CPU or
keep guessing. Admission reserves an in-flight slot atomically with the check,
so a concurrent burst cannot all pass before failures land; a successful login
clears the counter, and non-credential errors release their reservation
without consuming quota. Limiter keys are fixed-size SHA-256 digests of the
normalised email, the map is capped at 1024 live keys with oldest-first
eviction, and the login route validates email shape/length (at most 254 bytes)
and caps the request body at 16 KiB — an unauthenticated caller cannot grow
server memory with oversized addresses. Restarting clears lockouts, which is an
acceptable trade for a single-user instance; only credential failures are
counted, not database/configuration errors.

## Image keys and responses

The `/api/catalog/image/set/{key}` route requires a `CurrentUser` session so an
anonymous caller cannot trigger outbound CDN fetches or grow the permanent
`images` table. It validates the key before any CDN URL or SQLite write
(`images::normalize_image_key`) using the same normalised set-number rule as
catalog lookups. Cache lookups and stores also reject invalid keys directly, so
a caller cannot grow the permanent `images` table with junk.

Cached and served `Content-Type` is restricted to raster image types; SVG and
other active content are rejected rather than re-served from our origin.
Responses carry `X-Content-Type-Options: nosniff`, and missing-image 404 responses
carry `Cache-Control` so known misses are not re-requested on every page load.

Image downloads are capped at **5 MiB** before storage, including
gzip/deflate-expanded bodies: a declared `Content-Length` over the cap is
rejected early, and the reader is bounded with `Read::take(limit + 1)`. An
oversized image is a transient `image_unavailable` error, not a permanent miss,
and is never written to SQLite.

## Input bounds

Accepted numeric values are capped far below arithmetic overflow: copy quantity
≤ 10,000, piece count ≤ 1,000,000, minifig count ≤ 100,000, monetary fields
(purchase, appraisal, sale, retail) ≤ 1,000,000,000 EUR in cents, and
`brickset_public_gap_ms` 1–3,600,000 ms. Settings secrets are capped at 4,096
characters (the Brickset key pool at 16 KiB with newline/comma/semicolon
separators), optional text at 2,048 characters and BrickOwl country at 64; other
control characters are rejected. Aggregate SQL uses SQLite `TOTAL()`/`ROUND()`
casts and Rust arithmetic uses saturating operations so extreme values cannot
panic or make collection reads fail with an overflow error.

## SQL

Every value is bound. The single interpolated fragment in the codebase is the
`ORDER BY` clause in `services/kits.rs`, chosen from a closed set of match arms —
an unknown `sort` parameter falls through to the default, so the request string
never reaches the query. Search `LIKE` patterns escape `%`, `_` and `\` before
binding with `ESCAPE '\'`, so user text matches literally rather than acting as
a wildcard.

## Static file serving

The SPA fallback refuses any path containing `..` and only serves files that
already exist under `STATIC_DIR`; everything else gets `index.html`. Verified by
request: `/../backend/Cargo.toml` and its encoded form return the SPA, not the
file.

## Secrets

`prd.env` is gitignored and holds the bootstrap password and optional provider
credentials. The in-app **Settings** screen can also store provider API keys and
the four BrickLink OAuth values in the SQLite `app_settings` table (migration
`0015_app_settings.sql`), overriding the corresponding environment variables for
the running process.

Saved provider secrets are **write-only through the API and UI**: `GET
/api/settings` returns only `{configured, source}` status (plus the Brickset key
count), never the value; `PUT /api/settings` never echoes a secret in its
response; and the Settings form starts every secret input blank rather than
prefilling it. Providers receive the effective settings in memory to make
outbound calls; settings update responses and logs do not include secret
values. Outbound failure logs record only a redacted URL (scheme, host, path —
never query strings, fragments or userinfo) and a safe transport error kind or
status code, never `ureq`'s Display string (which embeds the request URL or an
invalid header value). Regression tests in `tests/security_logging.rs` fail if
provider credentials appear in captured WARN logs. Empty secret fields keep the
saved value, and the explicit remove action
sends an empty string to delete the app override and fall back to the
environment. `ProviderSettings` uses a redacted `Debug` implementation.

Because a saved key is stored in the database, treat the SQLite data volume and
its backups as secret-bearing, just like `prd.env`. Do not paste env contents or
saved keys into an issue, a log line, or a container command — `docker inspect`
shows environment variables, and a database backup contains saved app overrides.
`make server-backup` writes mode `0600` snapshots to `./backups/`; store off-host
copies encrypted and access-controlled. The Caddy data volume and
`docker/caddy/tls/` hold TLS/CA private keys and need the same protection.

## Dependencies

Rust dependencies are pinned by `Cargo.lock`, which is committed. Also committed:
`package-lock.json`. Update both with review — `cargo update` and `npm update`
are not routine maintenance, they are code changes. CI installs pinned
`cargo-audit` 0.22.1 (compatible with Rust 1.94) and runs it against
`backend/Cargo.lock` on every pull request and push to `main`, so an
advisory-flagged crate fails the gate.
