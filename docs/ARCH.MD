# Architecture

A single container: one Rust binary that serves both the JSON API and the built
SPA. Same origin, so session cookies are first-party and there is no CORS
surface to get wrong.

```text
                       ┌──────────────────────────────────────────┐
   Browser ──────────▶ │  lego-tracker (Axum)                     │
                       │                                          │
                       │  /api/*      ──▶ handlers ──▶ services   │
                       │                              │     │     │
                       │                    providers ┘     ▼     │
                       │            keyed APIs /    repositories  │
                       │            public scrapers  (SQL only)   │
                       │  everything  ──▶ frontend/dist (SPA)     │
                       │                              │           │
                       │                              ▼           │
                       │                  SQLite (WAL)            │
                       │            kits · copies · parts         │
                       │   catalog_cache · price_cache · images   │
                       └───────────────────────┬──────────────────┘
                                               │ paced, cached
                                               ▼
                     providers: keyed Brickset/Rebrickable APIs
                     (optional) → public price scrapers
                     (current order: Brickset → BrickOwl → BrickLink)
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

## Persistence: repositories own SQL

`backend/src/repositories/` is the only layer that executes SQL. Each aggregate
has a module (`kits`, `copies`, `parts`, `stats`, `accounts`, `pricing`,
`catalog_cache`, `part_catalog`, `sessions`, `images`, `health`) returning typed
rows or domain structs. Services own validation, ownership, pricing calculations
and error mapping; handlers parse and delegate. This keeps raw SQL auditable and
scoped without an ORM.

## Providers: keyed APIs with public fallbacks

External sources live in `backend/src/integrations/` behind one `Provider` interface with capability
flags and methods (`supports_catalog`, `supports_prices`, `supports_parts`,
`supports_part_list`, `supports_images`, `canonical_image_key`, `image_urls`).
Each provider has one folder: `brickset/`, `rebrickable/`, `brickowl/`,
`bricklink/`. `public` holds keyless pages, CSVs and image CDNs; `brickset/` and
`rebrickable/` additionally expose an optional `keyed` API client when their API
key is set. Every folder exposes exactly one public provider (keyless, always
configured) and at most one keyed provider (`requires_credentials()`, configured
only with its own key). `build.rs` scans `src/integrations/*/mod.rs`
and generates the module table and `provider_folders()`; `discover_providers()`
consumes that table and sorts keyed providers ahead of public fallbacks. There is
no hand-maintained provider list, and provider identity is dynamic: each provider
supplies `id()` and `label()`, which travel with pricing provenance and cache
entries instead of living in a shared enum. The registries and image source
resolver filter that set by capability dynamically, so application code never
names a provider. Shared normalisers and wire types live in `integrations/model.rs`,
and the static LDraw colour table in `integrations/colours.rs`. The services only
see the normalised types (`SetPage`, `Quote`, `PartRecord`). Providers own the wire
only; validation, caching, provenance and collection rules stay in `services/`.
`tests/provider_discovery.rs` enforces the discovery and public/keyed contract
without hard-coding provider names.

| Capability | Keyed API provider | Public fallback / scraper |
| --- | --- | --- |
| Set facts | Brickset API, then Rebrickable API | Public Brickset page |
| Part names | Rebrickable API | Rebrickable parts CSV |
| Prices | — | Brickset, BrickOwl and BrickLink public pages |
| Pictures | — | Keyless image CDNs, stored as bytes |

Keys are optional: an unset key marks that provider unconfigured and the registry
falls through to the public route. A configured API that fails also falls
through rather than blocking the form. Public scrapers are paced (750 ms; keyed
APIs 100 ms) so a pasted bulk import cannot burst a site into a 429.

## The catalog

Typing `4514` for Lion Knights' Castle by hand is the most tedious part of using a
tracker, and it is the one part a catalog can answer. So the app does — **with no
account or API key required**, and optional Brickset/Rebrickable keys for a
structured, nicer-to-share API path.

Brickset's *public set page* needs nothing and carries RRP plus current New/Used
market values; Rebrickable's *public parts CSV* needs nothing either. When the
keyed APIs are configured they are preferred for set facts and part lookups, with
the public routes kept as fallbacks.

```text
  GET /api/catalog/set/10305
        │
        ├─ services::catalog::lookup     ← what happens to YOUR data
        │     │
        │     ├─ ProviderRegistry         ← discovered providers behind traits
        │     │     ├─ Brickset API        (keyed, when configured)
        │     │     ├─ Rebrickable API     (keyed, when configured)
        │     │     └─ Public Brickset     (keyless fallback)
        │     │     ├─ normalize_set_number   (10305 → 10305-1, before any request)
        │     │     ├─ cache hit? → answer, spend 0 requests, work offline
        │     │     └─ miss → 1 fetch on spawn_blocking → store permanently
        │     │
        │     └─ images::get              ← the picture, stored as bytes
        │
        └─ ImportedKit { kit, RRP, market value, image_url, from_cache }
```

Five decisions that were not obvious:

| Decision | Why |
| --- | --- |
| **Parse `<dt>`/`<dd>` pairs, not prose** | The public-page fallback is a definition list. That structure is a contract the site has kept for years; a regex over "RRP £344.99" would break on the next layout tweak. Keyed API responses are JSON instead. |
| **Images as bytes in SQLite, not a URL** | A CDN can withdraw an image, and a collection maintained for years should not lose its pictures. It also means the browser never talks to a third party. |
| **Part pictures are requested by colour name, not colour id** | BrickLink and Rebrickable number colours differently (`4` is Orange on one, Red on the other). Since image bytes are cached forever, using an id in the wrong namespace would cache a wrong-coloured picture permanently. The name is resolved through the shared table in `integrations::colours` (re-exported as `images::colour_id`), and only the LDraw namespace is asked. |
| **No cache expiry at all** | A set's name and pieces never change, and the price fields are explicitly a snapshot (`fetched_at`). A TTL would only add a way to lose data and spend a request. Cache hits return the stored `fetched_at`, not the time of the request. |
| **Cache the misses too** | Most obscure parts have no picture. Re-asking three CDNs on every page load would be slow and rude. `missing = 1` means "we looked" — but only after a confirmed miss, never after a 429 or a transient network error. |
| **Keys are optional, not required** | An unset key marks that provider unconfigured and the public route still answers, so a fresh install has the feature with no setup. |

Money and catalog facts stay separate. A lookup fills in what the catalog knows
and **never overwrites the retail price or notes you typed** — those are money you
actually spent. The catalog's RRP is offered only into an empty price field.

The catalog's New and Used snapshots are kept as the kit's latest market data,
with the stored `fetched_at`. An explicit price rescan writes the same snapshot
shape (sealed mean / opened mean); whichever cache has the later `fetched_at`
wins. A copy's **Worth now** resolves in one order: its manual appraisal, else
the latest market snapshot for its condition (sealed → New, opened → Used), else
the kit's retail price, else unknown (`null`, shown as `—`) — never a fabricated
€0.00. The copy row reports where that value came from and whether the market
snapshot is stale. Paid is always manual.

Pictures are served only to a `CurrentUser` session, even though they are not
collection data: the route can trigger an outbound CDN fetch and write a
permanent cache row, so anonymous callers must not be able to grow it. Pixels
are cached and served only for raster MIME types (SVG is rejected), responses
carry `X-Content-Type-Options: nosniff`, and a missing-image 404 carries
`Cache-Control` so a known miss is not re-requested on every page load.

### Part names

The parts screen asks for a name and a category, and the part number is the one
thing a collector reliably knows. `GET /api/catalog/part/3001` fills the rest
from the keyed Rebrickable API when configured, otherwise from Rebrickable's
public parts list.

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
found" — which is exactly what happened the first time.
`integrations::rebrickable::public::inflate` now checks the `1f 8b` magic explicitly.

Coverage is not total: Rebrickable's list has no row for some numbers that do
exist (e.g. `4073`), so a miss is reported as a miss rather than guessed at.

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
  POST /api/pricing/refresh             ← 1 per owned set, sequential, 400 ms apart
```

The UI is a popup opened from the Collection **Actions** menu, not a separate
navigation destination: **View current prices** opens it; **Update prices** opens
it and starts the full scan. The popup is a compact summary (three headline
cards, coverage caption, source list, update status and final report) — it does
not repeat the per-set table; the Collection list and kit detail carry each
set's New/Used estimates and Worth now. While the scan runs, the popup polls
`refresh-status` for a determinate progress bar (or an indeterminate preparing
state), the current set and the refreshed/unpriced/failed counts, then renders
the final report. The status is read from the same per-owner `RescanGuard` permit
that holds the one-per-owner lock, so it is owner-scoped and disappears when the
permit drops.

| Column | Where it comes from |
| --- | --- |
| **Introduction** | the answering source's RRP, else the retail price recorded on the kit |
| **Sealed** | `New` from the source that answered |
| **Opened** | `Used` / `New (Complete)` from the source that answered |

The sources are asked **in discovery priority order** and **every configured one
is asked**: the shown figure is the **mean** of the values discovered, not one
source's quote. Two marketplaces disagreeing about what a box is worth is
information, so the aggregate keeps every figure and reports both their mean and
its workings. These price sources are **public web-page scrapers**, behind the
same `Provider` interface as any provider: no account, no API key, no OAuth.

| Order | Source | Sealed | Opened | RRP |
| --- | --- | --- | --- | --- |
| 1 | Brickset | `Current value → New` | `Current value → Used` | yes |
| 2 | BrickOwl | cheapest `New (Sealed)` lot | cheapest `New (Complete)` lot | no |
| 3 | BrickLink | — | — | no |

Two of the three cannot answer from the app today, and both facts were measured
rather than assumed:

- **BrickLink** returns 200 with **zero price characters** — the prices arrive by
authenticated AJAX — and its price guide answers `202` with a zero-byte body to
anything that is not a browser session.
- **BrickOwl** serves its catalog page to `curl` (200, ~70 KB, real euro lot
prices) but answers **403 to the Rust client** consistently, seconds apart from a
successful `curl`. That is TLS-fingerprint / WAF bot filtering, not rate limiting,
and the load was identical. The client is left as it is: impersonating a browser
fingerprint to defeat a bot wall is evasion, and this app asks public pages
politely rather than pretending to be Chrome.

So the honest position is that **Brickset normally carries the mean on its own**,
and the other two are asked and reported as silent. A source that returns no
figure contributes nothing to the mean, and the row names only the sources that
did. `examples/price_probe.rs` is how you find out either has changed.

A refusal is not hidden: `POST /pricing/refresh` returns `refused`, naming each
source that answered with an error and how many sets it refused, and a single-set
refresh returns `refused_sources` on the row. Refusals are retained even when
every source fails for a set, so a set recorded in `failed` still contributes to
the refused-source counts. Without it a blocked source would be invisible — the
mean would quietly cover fewer figures than the screen's source list suggests,
and nobody could tell a one-source mean from a three-source one.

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
| **A full rescan is sequential, gap-padded and one-per-owner** | 400 ms between sets and 250 ms between sources is roughly a person clicking. A parallel burst is how a free public page starts answering 429 to everybody; `state::RescanGuard` refuses a concurrent run for the same owner with `409 rescan_in_progress`, and its permit also carries live, owner-scoped progress for the popup. |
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

The totals carry three figures, each with a signal and a percentage:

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
| **Pieces** = Σ(copy qty × set pieces) + Σ(part qty) | `stats.rs` |
| A copy is worth its **appraised value, else latest market for its condition, else retail**, × qty | both |
| **Worth** = live kit copies + loose parts | `stats.rs` |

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

`GET /api/export.xlsx` → `services/export/` → one workbook, four sheets. It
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
request.

## Sessions

```text
  cookie: 32 random bytes, hex          (the browser holds this)
  db:     sha256(cookie)                (a leaked read cannot be replayed)
  expiry: epoch seconds in SQL          (not a string compare)
```

Passwords are Argon2id. Login answers the same message for "no such account" and
"wrong password", and runs a dummy verification when the account is missing so
the timing matches. Passwords are capped at 128 characters before hashing, so a
megabyte-scale body cannot be turned into a KDF workload. Registration,
authentication and the login throttle all share `accounts::normalise_email`
(`trim().to_lowercase()`), so non-ASCII addresses cannot produce different
throttle and authentication keys. Failed attempts are throttled per email
(`state::LoginLimiter`, 5 per 5 minutes, `429 too_many_attempts`). Expired
sessions are purged at boot and every 6 hours while the server runs.

Cacheable external lookups (catalog set, part and image) take a striped
`state::KeyedLocks` stripe keyed by the **canonical** request key (normalised set
number, normalised part number, canonical image key), so aliases of the same
resource share one lock and two concurrent cold requests do not both hit the
upstream; the second re-reads the cache after the first finishes.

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
whichever happens first.

## Frontend

No router library — `src/lib/router.ts` is 40 lines over `history` +
`popstate`, which is all the screens need. Prices are a `PriceModal` popup opened
from the Collection **Actions** menu, not a route. Data lives in `src/lib/stores.ts`:
mutations call `refresh()` rather than patching in place, because the totals are
the backend's answer and recomputing them client-side is how the two views drift
apart.

### Bulk import

`components/BulkImportModal.svelte` turns a pasted list of set numbers into kits.
The work runs in the client, one set at a time, over the endpoints the single form
already uses: `GET /catalog/set/<number>`, `POST /kits`, `POST /kits/<id>/copies`.
That is a deliberate trade. A batch endpoint would answer once, at the end, and the
useful property here is a row that finishes as it finishes — plus a retry that
repeats only the step that failed (a kit that saved but whose copy did not is
retried as a copy, never as a second kit).

The rules worth knowing live in `lib/bulkImport.ts` and are unit-tested there:
what can be a set number, when two pasted numbers are the same set (`10305` and
`10305-1` are), which entries are skipped because you already own them, and the
50-set ceiling that keeps a cold cache under a minute of requests. The plan is
**frozen** when a run starts: the `refresh()` at the end puts the new kits into
`$kits`, which would otherwise re-classify them as already owned and empty the
results list as it filled.

