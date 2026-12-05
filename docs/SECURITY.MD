# Security

## Sessions

- Passwords are hashed with **Argon2id** (default parameters) and a per-password
  random salt. Verification is constant-time.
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

## Why `COOKIE_SECURE` matters

`Secure` is off by default so `cargo run` works over plain HTTP on localhost. A
deployed instance that leaves it off sends the session cookie in the clear, and
anyone on the path can steal the session. `prd.env.example` sets it `true`; if you
copy that file you are already correct.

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
first account is created from `BOOTSTRAP_EMAIL`/`BOOTSTRAP_PASSWORD` or the
in-app form, whichever comes first, and the bootstrap is a no-op on every later
boot — a restart never resurrects a deleted account or resets a changed password.

## Login enumeration

Login returns one message for both "no such account" and "wrong password", and
runs a dummy Argon2 verification when the account is missing so the two paths take
comparable time. An unauthenticated caller learns nothing about which addresses
exist.

## SQL

Every value is bound. The single interpolated fragment in the codebase is the
`ORDER BY` clause in `services/kits.rs`, chosen from a closed set of match arms —
an unknown `sort` parameter falls through to the default, so the request string
never reaches the query.

## Static file serving

The SPA fallback refuses any path containing `..` and only serves files that
already exist under `STATIC_DIR`; everything else gets `index.html`. Verified by
request: `/../backend/Cargo.toml` and its encoded form return the SPA, not the
file.

## Secrets

`prd.env` is gitignored and holds the bootstrap password. Nothing else in the
app reads a secret. Do not paste its contents into an issue, a log line, or a
container command — `docker inspect` shows environment variables.

## Dependencies

Rust dependencies are pinned by `Cargo.lock`, which is committed. Also committed:
`package-lock.json`. Update both with review — `cargo update` and `npm update`
are not routine maintenance, they are code changes.
