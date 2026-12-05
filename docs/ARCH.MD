# Architecture

A single container: one Rust binary that serves both the JSON API and the built
SPA. Same origin, so session cookies are first-party and there is no CORS
surface to get wrong.

```text
                       ┌──────────────────────────────────────────┐
   Browser ──────────▶ │  lego-tracker (Axum)                     │
                       │                                          │
                       │  /api/*      ──▶ handlers ──▶ services   │
                       │  everything  ──▶ frontend/dist (SPA)     │
                       │                        │                 │
                       │                        ▼                 │
                       │                  SQLite (WAL)            │
                       └───────────────────────┬──────────────────┘
                                               │ optional
                                               ▼
                              BrickLink Store API (OAuth 1.0a)
```

## The data model, and why it is split this way

The central decision: **a set and a box are different things.**

```text
  kits (what a set IS)          copies (the boxes you OWN)
  ─────────────────────         ───────────────────────────
  set_number  "10305"           kit_id      ──▶ kits.id
  name        Lion Knights…     condition   sealed|complete|built|incomplete
  theme       Icons             quantity    3        ← identical duplicates
  piece_count 4514              paid        35000    ← cents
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

Loose parts are a third table, deliberately flat:

```text
  parts
  ─────
  name "Brick 2x4"  color "Light Bluish Gray"  quantity 300  unit_value 4c
```

Per-unit value rather than a total, because that is what stays true when you dig
out twenty of them.

## The BrickLink catalog

Typing `4514` for Lion Knights' Castle by hand is the most tedious part of using a
tracker, and it is the one part a catalog can answer. BrickLink is optional and
strictly a **source of set facts** — never of money, and never a dependency.

The split mirrors the rest of the app: `src/bricklink.rs` knows the wire (OAuth
signing, routes, envelope) and `src/services/catalog.rs` knows what accepting a
lookup does to your collection. Either can be tested without the other, and
neither needs a network.

```text
  GET /api/catalog/set/10305?refresh=false
        │
        ├─ services::catalog::lookup      ← what happens to YOUR data
        │     │
        │     └─ bricklink::fetch_set    ← the wire
        │           ├─ validate_set_number   (before any request: junk costs nothing)
        │           ├─ cache hit? → answer, spend 0 requests
        │           └─ miss → 2 signed GETs on spawn_blocking → write cache
        │
        └─ ImportedKit { kit: KitIn, parts, from_cache }
```

Four decisions that were not obvious:

| Decision | Why |
| --- | --- |
| **OAuth 1.0a, HMAC-SHA1, hand-rolled** | BrickLink offers nothing else, and the signature is ~30 lines against `hmac`+`sha1`. Pinned by the published `photos.example.net` test vector, computed independently. |
| **Blocking `ureq` on `spawn_blocking`** | A second async TLS stack is a real memory cost against a 2 GiB budget, and catalog lookups are rare. The reactor stays free; the call never runs on it. |
| **Cache in SQLite, 30 days** | BrickLink rate-limits per day. Set facts do not change. `bricklink_cache` stores the raw `data` member under `set:10305` / `subsets:10305`. |
| **Unconfigured is not an error** | `BrickLink::from_env()` always succeeds; it just reports `is_configured() == false`. A tracker must not fail to boot because an optional integration is unset. |

Importing is deliberately lossy in one direction only: it fills in what the
catalog knows (name, theme, pieces, minifigs, year) and **preserves what it
cannot** (your retail price, your notes). `catalog::to_import` reads the existing
kit to keep those, which is why lookup takes a `kit_id` when editing.

## The totals

Four rules, implemented in `src/services/stats.rs` and repeated in the kit
aggregate query so the dashboard and the list can never disagree:

| Rule | Where |
| --- | --- |
| A **live** copy is not deleted and not sold | both |
| **Pieces** = Σ(copy qty × set pieces) + Σ(part qty) | `stats.rs` |
| A copy is worth its **appraised value, else the set's retail price**, × qty | both |
| **Worth** = live kit copies + loose parts | `stats.rs` |

`sold_at IS NOT NULL` is what removes a copy from the worth without deleting its
row. That is the whole reason selling is a column and not a delete.

## Request lifecycle

```text
  POST /api/kits
    │
    ├─ CurrentUser::from_request_parts   ← session cookie → sha256 → sessions row
    │      missing/expired → 401 {"error":{"code":"not_authenticated",…}}
    │
    ├─ handler (api.rs)                  ← parse only
    │
    ├─ services::kits::create_kit        ← rules: validate, dedupe, insert
    │      violation → ServiceError      → 400/409 {"error":{"code",…}}
    │
    └─ 201 KitOut
```

Authentication is a **type**, not a guard: a handler that touches collection data
takes `CurrentUser`, so there is no route in the table that can be written
without it. Ownership is a parameter of every service call, never read from the
request.

## Sessions

```text
  cookie: 32 random bytes, hex          (the browser holds this)
  db:     sha256(cookie)                (a leaked read cannot be replayed)
  expiry: epoch seconds in SQL          (not a string compare)
```

Passwords are Argon2id. Login answers the same message for "no such account" and
"wrong password", and runs a dummy verification when the account is missing so
the timing matches.

## Single-account by design

Registration is open only while `users` is empty. After that it answers 403: on a
personal instance, a second account is a second invisible collection, not a
feature. The first account comes from `BOOTSTRAP_EMAIL`/`BOOTSTRAP_PASSWORD` or
from the in-app form, whichever happens first.

## Frontend

No router library — `src/lib/router.ts` is 40 lines over `history` +
`popstate`, which is all four screens need. Data lives in `src/lib/stores.ts`:
mutations call `refresh()` rather than patching in place, because the totals are
the backend's answer and recomputing them client-side is how the two views drift
apart.
