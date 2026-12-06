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
                       │            kits · copies · parts         │
                       │            catalog_cache · images (BLOB) │
                       └───────────────────────┬──────────────────┘
                                               │ keyless, one-off
                                               ▼
                              Brickset public set page
                              + image CDNs (bytes stored locally)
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

## The catalog

Typing `4514` for Lion Knights' Castle by hand is the most tedious part of using a
tracker, and it is the one part a catalog can answer. So the app does — **with no
account, no API key, and no configuration at all.**

That last part is the design. BrickLink's API needs OAuth credentials behind a
LEGO ID account, and Rebrickable's own docs say their API is "severely
overloaded" and point you at CSV downloads. Brickset's *public set page* needs
nothing, and carries more pricing than BrickLink's Store API did: RRP in three
currencies plus a current New/Used market value.

```text
  GET /api/catalog/set/10305
        │
        ├─ services::catalog::lookup     ← what happens to YOUR data
        │     │
        │     ├─ catalog::Source          ← the wire: fetch + parse the page
        │     │     ├─ normalize_set_number   (10305 → 10305-1, before any request)
        │     │     ├─ cache hit? → answer, spend 0 requests, work offline
        │     │     └─ miss → 1 GET on spawn_blocking → store permanently
        │     │
        │     └─ images::get              ← the picture, stored as bytes
        │
        └─ ImportedKit { kit, RRP, market value, image_url, from_cache }
```

Five decisions that were not obvious:

| Decision | Why |
| --- | --- |
| **Parse `<dt>`/`<dd>` pairs, not prose** | The details block is a definition list. That structure is a contract the site has kept for years; a regex over "RRP £344.99" would break on the next layout tweak. |
| **Images as bytes in SQLite, not a URL** | A CDN can withdraw an image, and a collection maintained for years should not lose its pictures. It also means the browser never talks to a third party. |
| **Part pictures are requested by colour name, not colour id** | BrickLink and Rebrickable number colours differently (`4` is Orange on one, Red on the other). Since image bytes are cached forever, using an id in the wrong namespace would cache a wrong-coloured picture permanently. The name is resolved through one table, and only the LDraw namespace is asked. |
| **No cache expiry at all** | A set's name and pieces never change, and the price fields are explicitly a snapshot (`fetched_at`). A TTL would only add a way to lose data and spend a request. |
| **Cache the misses too** | Most obscure parts have no picture. Re-asking three CDNs on every page load would be slow and rude. `missing = 1` means "we looked". |
| **Unconfigured is not a state** | There is nothing to configure, so there is no "integration off" path, no 503, and no way for a fresh install to be missing the feature. |

Money and catalog facts stay separate. A lookup fills in what the catalog knows
and **never overwrites the retail price or notes you typed** — those are money you
actually spent. The catalog's RRP is offered only into an empty price field.

`bricklink.rs` is kept but is now optional: nothing in the app needs it.

### Part names

The parts screen asks for a name and a category, and the part number is the one
thing a collector reliably knows. `GET /api/catalog/part/3001` fills the rest
from Rebrickable's public parts list.

That list is a 1 MB CSV (65,057 rows) and it is **fetched, never vendored**:
Rebrickable's docs say to review the Terms for "restrictions/allowed use of the
API and the data it provides", and reading a row over HTTP when someone needs it
is ordinary use, where copying the whole table into this repository would be
redistribution. Two caches make that cheap, both permanent:

| Cache | Holds | Why no TTL |
| --- | --- | --- |
| `part_catalog_source` | the CSV body, once | a part's name does not change, and re-downloading a megabyte to answer one question is rude |
| `part_catalog` | one row per number, misses included (`found = 0`) | the second lookup is free and works offline; a miss must not be re-scanned per keystroke |

One trap worth recording: the CDN serves the `.csv.gz` as
`application/octet-stream` with **no** `Content-Encoding`, so nothing decompresses
it. Reading it as text yields 1 MB of gzip bytes and every lookup answers "not
found" — which is exactly what happened the first time. `partcatalog::inflate`
now checks the `1f 8b` magic explicitly.

Coverage is not total: Rebrickable's list has no row for some numbers that do
exist (e.g. `4073`), so a miss is reported as a miss rather than guessed at.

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

## Export

`GET /api/export.xlsx` → `services/export.rs` → one workbook, four sheets. It
calls `stats::collection_stats`, `kits::list_kits`, `copies::list_copies`, and
`parts::list_parts` — the identical functions the four screens call — so the file
is a *view* of the collection, not a parallel calculation that can drift.

```text
  stats.rs      ─┐
  kits.rs        │
  copies.rs      ├─→ export::build → spawn_blocking(render) → Vec<u8> → .xlsx
  parts.rs      ─┘        │
                          └─ money(): cents → f64, exactly once
```

Two decisions are worth keeping:

- **Values, not formulas.** A `=SUM(Sets!J:J)` would be recomputed by Excel
  against whatever the reader did to the rows, and its answer would not be ours.
  The Summary sheet states that its totals are values covering live copies only.
- **Sold copies are in the file.** They are dimmed and marked `Sold` rather than
  omitted, because a ledger that quietly drops rows is not a ledger. The totals
  exclude them, exactly as the dashboard does.

Rendering runs on a blocking thread: `rust_xlsxwriter` is synchronous and a large
collection would otherwise hold a runtime worker.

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
