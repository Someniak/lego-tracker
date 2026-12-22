# Frontend conventions (Svelte 5 SPA)

These are project rules. Follow them exactly when touching anything under
`frontend/`. Repo-wide context is in [`../AGENTS.md`](../AGENTS.md).

## Dialogs & confirmations — never use native browser dialogs

Do **not** use `confirm()`, `alert()`, or `prompt()`. They cannot be styled,
they block the thread, and they look like a browser warning rather than part of
the app. Use:

- **Confirmations** (anything destructive: delete a kit, remove a copy, mark a
  set sold) — `src/components/ConfirmModal.svelte`.
- **Notifications / feedback** (success, errors) — `flash(message, "err")` from
  `src/lib/stores`.

### ConfirmModal usage pattern

The modal is presentation-only; the caller owns the open state and the action.
Drive it from a `pending` state object and run the real work in `onconfirm`:

```svelte
let pending = $state<{ title: string; subtitle: string; confirmLabel: string; run: () => Promise<void> } | null>(null);
let busy = $state(false);

async function runPending() {
  if (!pending) return;
  busy = true;
  try { await pending.run(); }
  catch (err) { flash(err instanceof ApiError ? err.message : "Something went wrong.", "err"); }
  finally { busy = false; pending = null; }
}

function askDelete(item: { id: number }) {
  const id = item.id; // capture, don't close over mutable state
  pending = { title: "…", subtitle: "…", confirmLabel: "Delete",
    run: async () => { await api.del(`/kits/${id}`); await refresh(); flash("Deleted."); } };
}
```

See `src/routes/KitDetail.svelte` for working examples.

## Data flow

- The collection (kits, stats, themes) lives in `src/lib/stores.ts` and is
  loaded by one `refresh()`. After any mutation, call `refresh()` rather than
  patching the stores: the totals are computed by the backend, and recomputing
  them in the client is how a dashboard drifts from its list.
- HTTP goes through the `api` wrapper in `src/lib/api.ts`. On error show
  `err.message`; branch on `err.code`.
- **Condition tags are per condition, never one preferred chip.**
  `kit.conditions` carries every owned condition with its own box count; render
  them through `ConditionTags.svelte`. Every tag carries `×N`, and the list view
  reads quantity and condition together instead of duplicating an Owned column.
- **The Collection list has one stock-style Value cell, not four money columns.**
  Lead with the bold total value and a tinted up/down pill showing the signed
  EUR gain and percentage — e.g. `↑ +€200.00 (+67%)` — followed by Paid and —
  only when it adds information — Retail price; Market New/Used with a
  “Last updated” date sits on a second line. Omit an unknown/duplicate retail value and omit the Market line
  when neither quote exists instead of printing `—`. Keep Paid and Total value
  unknown as `—`, never €0. All lines share `leading-5`; the block is
  left-anchored after Condition and fits in `25rem` without wrapping, with the
  date group unbreakable. `ValueChangeBadge` owns the tinted pill styling;
  `ownedValueChange` owns the signed movement — percent is always
  `(total value − Paid) / Paid`, and a known Paid €0 shows only the gain amount
  because percentage has no base. The Dashboard's Collection worth stat uses
  the same amount + percentage shape.

## The catalog lookup

`src/components/CatalogLookup.svelte` is the "Fetch details" control inside the kit
form. Four rules there are deliberate, not accidents:

- **Manual trigger, never on-blur.** The first lookup for a set spends a request
  (after that it is cached forever), and someone typing `1030` on the way to
  `10305` would fire four of them.
- **The form decides what to overwrite**, not the lookup. `KitFormModal`'s
  `applyCatalog()` fills name/theme/pieces/minifigs/year and only puts the
  catalog's RRP into an **empty** price field — money you entered is never
  replaced by a market figure.
- **Add kit is a two-step wizard.** Both steps keep the same compact `max-w-md`
  modal width. Step 1 has the two-step stepper and one condensed search row: a
  leading magnifier icon inside the set-number input with the compact primary
  Fetch details button beside it. Step 2 groups fields into separate bordered
  sections: a fetched catalog hit reuses `CatalogResultCard` with no
  Use/Refresh actions, or manual/editing shows editable fields; then the
  optional Add a copy now checkbox expands the copy fields inside its own
  section. Keep that copy section concise: label and placeholders only, no
  subtitle paragraph or permanent paid/worth explainer. The footer Back button
  is the only return to lookup. Editing an existing kit reuses the exact same
  `max-w-md` modal, `setNumberSearch` inline set-number/Fetch details row and
  bordered field-section styling, with editable fields and no stepper. Enter in
  the set-number field triggers Fetch details, never a form submit. Do not dump
  the whole form in step 1 or reintroduce the old locked-fields helper
  paragraph. The search row is one line: leading search icon inside the
  set-number input and the Fetch details button beside it (`CatalogLookup` uses
  `display: contents` when prominent so its result/error children span the grid
  below).
- **Fetched catalog facts reuse the same result frame in step 2, not form fields.**
  `CatalogResultCard` is shared: step 1 renders the compact picture/text frame
  with Use these details / Refresh; step 2 renders the exact same frame without
  those buttons, followed by the Notes field. State still carries the applied
  values for submit. Manual fallback and editing keep real editable inputs.
- **Keep the lookup result card compact.** A `4rem` thumbnail sits beside the
  set number/name and two muted metadata lines, with compact Use these details /
  Refresh actions in step 1. Do not show a Found/(saved) status label or restore
  the oversized thumbnail, stacked uppercase header or big button block.
- **New copies default to `sealed`.** The Add kit copy section, Add/Edit copy
  dialog and pasted-list import all reset condition to `sealed`; the user can
  switch to complete/built/incomplete explicitly.
- **Copy forms do not ask for Worth now.** Worth comes later from the catalog
  lookup / price-scan market snapshot (fallback retail). Both `KitFormModal`
  (copy step) and `CopyFormModal` omit the field and submit `value_cents: null`;
  do not reintroduce a manual appraisal input.
- **Gift copies use retail price as their cost basis.** Both copy forms offer a
  **Received as a gift** checkbox (`is_gift`). It disables the Paid input and
  clears `purchase_price_cents`; the backend then derives
  `effective_paid_cents` from the set's retail price (`paid_source = "gift"`) so
  gain is measured against retail instead of an artificial €0 baseline. Copy
  rows label gifts `gift (retail price €…)`, never `paid €…`.
- **Catalog facts are editable only when lookup recovers nothing.**
  In the add wizard's step 2, `KitFormModal` keeps name, theme, year, pieces,
  minifigs and retail `readonly` while lookup is available. `CatalogLookup`
  calls `onempty` on any error or a result with no set name; only then does
  `manualDetails` unlock the fields, and step 1 offers **Enter details
  manually**. Notes and copy fields stay editable; submit stays disabled while
  locked details are empty. `prominent` makes Fetch details the primary step-1
  action.
- **Images come from our own origin** (`/api/catalog/image/set/<number>`), never a
  hotlinked CDN URL. The backend stores the bytes. The route requires the normal
  same-origin session (the `<img>` request carries the cookie) and serves only
  raster image types with `nosniff`.
- **A failure is recoverable in place.** The error box carries a Retry button
  rather than closing the form, and unlocks the catalog fields for manual
  entry: the catalog being down should not cost the user the fields they need
  to save the set.

## Pictures

`SetThumb.svelte` is the one place a set picture is rendered, used by the
collection grid/list and the kit page. Two rules:

- **Always build the URL with `setImagePath`** from `lib/api.ts`, never by
  concatenating. `setImagePath` normalises `10305` to `10305-1`; every CDN keys
  on the variant form, and the bare number 404s on two of the three — so skipping
  it costs two wasted requests *and* stores a second, permanently-missed cache
  row for the same box.
- **A missing picture is normal.** Many old, promo or obscure sets have no
  render, so a miss falls back to a brick glyph and is remembered, rather than
  showing a broken-image icon or re-requesting on every render.
- **Pictures expand full-screen.** `SetThumb` is a keyboard-accessible trigger
  (Enter/Space) that puts the same-origin image into the shared
  `ImageLightbox`, mounted once by `App.svelte`. Clicking the enlarged image or
  the backdrop closes it, as does Escape; closing restores focus to the thumb.

## The price tool

`components/PriceOverview.svelte` is embedded on the **Dashboard** and renders
the current-price tiles (there is no standalone Prices route/tab or popup).
`src/lib/pricing.ts` holds the rules it uses, `src/lib/priceScan.ts` owns the
collection-wide rescan request/live status shared by Collection and Dashboard,
and `components/PriceScanStatus.svelte` renders the progress/report/retry block
on both screens. Things there are deliberate:

- **The tiles reconcile with Collection worth and Paid.** They derive from the
  `$stats` store (`by_condition` value/paid plus `kits_value_cents` and
  `total_spent_cents`), never from `/api/pricing` totals. Sealed + opened must
  equal Collection worth and its gain must equal Collection worth minus Spent on
  kits. Do not reintroduce the old introduction-price comparison.
- **Opening the Dashboard must never spend a request.** The stats come from the
  shared store; `GET /api/pricing` answers from the price cache only to know
  which sets need a fresh quote. The shared scan only posts the full rescan when
  the user presses **Actions → Update prices** in the **Collection** header. Do
  not add an on-mount rescan, and keep Export to Excel and **Update existing
  entries** in that same Actions menu rather than as separate header buttons. Keep the scan state in
  `lib/priceScan.ts` so Collection and Dashboard agree while a scan runs.
- **Update existing entries is explicit and polite.** The Collection Actions
  item posts `/api/catalog/refresh-existing` with a five-minute timeout, shows
  "Updating entries…" while disabled, refreshes the shared stores, and flashes
  updated/unchanged/failed counts. Disable it while a price scan runs and
  disable Update prices while it runs, because both write catalog/price data
  for the same kits.
- **The section is a summary, not a second collection table.** It shows the two
  price columns (sealed and opened; the combined total belongs to the stat strip
  and must not be repeated), the fresh-quote notice, and update/progress/report
  status. Per-set New/Used values and Worth now live in the Collection list and
  kit detail; do not re-add the old per-set table/search/sort/row-rescan or
  source panel.
- **A full rescan gets its own timeout.** `api.post` aborts at 30 s, which is right
  for a page read and wrong for one fetch per set. Use `requestWithTimeout`
  (2 minutes) for `/pricing/refresh`, or the button strands mid-run.
- **Scan progress is live, not simulated.** While the full rescan POST is in
  flight, poll `GET /api/pricing/refresh-status` (~600 ms) for the owner-scoped
  `running/total/completed/refreshed/unpriced/failed/current_set`, `active_sets`
  (`set_number`/`name`) and `sources` (`label`/`active`/`queried`) fields. Show
  an indeterminate bar while preparing and a determinate one once `total > 0`,
  show each in-flight set with its number and title, show the APIs queried so
  far with how many are active, and keep the counts visible. Disable the update
  button while running, and cancel the poll timer on completion. Refresh the
  stores after a scan because rescan data feeds collection worth, and reload
  `GET /api/pricing` when a mounted Dashboard panel sees the shared scan end.
- **The kit page shows its retail price plus prices and history.** Its header
  tiles cover You own, Pieces, Total value (with the signed gain against Paid
  beneath the value), Paid and **Retail price** (with `—` when none is
  recorded). `KitDetail.svelte` loads
  `GET /api/kits/{id}/prices` alongside copies. Its headline is the 3-day median
  of daily closes per condition (`typicalPrices` in `lib/pricing.ts`, anchored
  to the newest snapshot) with source chips; `PriceHistoryChart.svelte` draws
  the New/Used trend in accessible inline SVG (colour + legend, custom hover
  overlay, no native chart tooltip); the Price history disclosure is collapsed
  by default and paginates its snapshots (5 per page, newest first) with
  Newer/Older controls. Its rows put date, New/Used values and each source's
  own figure on separate lines in a responsive column layout, with stale flags.
  The kit header's **Actions** menu holds **Refresh prices** (one-set price
  refresh) and **Refresh set details** (POST `/kits/{id}/refresh-details`,
  2-minute timeout); disable both while either runs and keep the standalone
  Update price button out of the Market prices header.
- **A percentage is `null`, not `0`, when there is no base.** Use `signedPct` /
  `gainLine`; `0%` beside a real euro movement would read as "unchanged". An
  explicit €0 paid is plotted as a known base (`spent_known` / `total_spent_known`)
  and simply has no percentage.
- **Never build a Tailwind class by concatenation.** `DELTA_CLASSES` and the
  local badge map exist because the source scan cannot see a runtime string; a
  composed class silently renders unstyled.

## Dashboard visual language

The Dashboard is a light Grafana-style board: white canvas and flat white panels
with `1px` plate borders, one stat strip, one full-width price panel and two
breakdown panels. Panel headers are compact sentence case; text is night/steel,
metrics use darker Grafana threshold colours (`#37872d`, `#b42318`, `#b45309`,
`#3274d9`, `#8f5bb8`, `#d97706`) and brand red is saved for app actions. Show
each total once — the combined collection value is in the stat strip, not
repeated in Current prices. Do not bring back hero cards, dark charcoal, gradients,
uppercase eyebrows, nested rounded shadows or chip stacks.

## Bulk import

- **Bulk import fetches before it saves.** `BulkImportModal` auto-previews
  pasted numbers after a 250 ms debounce, sequentially looking each up and
  storing the `CatalogSet` in the row outcome (`ready` / `notfound` / `failed`).
  The Import button waits until previews settle and saves only `ready` rows
  using the cached result — no second catalog GET. The copy choice is Sealed by
  default plus Complete/Built/Incomplete, and a **No copies** option imports
  kits only (skip the copy POST; summary says “added without a copy”). Keep long
  paste/condition explanations out of the modal body; put them behind info
  tooltips and leave the row status, ready count and action buttons as the
  concise essentials. After a run, retry re-reads the catalog except
  `copyfailed` rows, which only repeat the copy request.

## Settings screen

`routes/Settings.svelte` is deliberately condensed and owns all optional
provider credentials/options; `SecretSettingField.svelte` renders each secret
field's badge and remove action. Every field is marked optional — keyless
fallbacks keep working. Secrets are write-only and a saved value must never be
read back or rendered: load configured/source statuses from `GET /api/settings`
into badges, leave secret inputs (`type="password"`; the Brickset key pool is a
textarea) blank, and never put a secret in a placeholder, title, error or toast.
On save send non-secret options, optional endpoint overrides (blank clears the
app override) plus non-blank secret inputs (blank secret fields are omitted so
the saved value is kept); after a successful PUT apply the returned statuses,
clear every secret input and flash. For a credential whose status source is
`app`, show an explicit remove action that PUTs an empty string for that field
(delete app override → env fallback). Keep the 8 endpoint overrides in the
collapsed `Advanced endpoint overrides` disclosure; deployment env config stays
out of Settings. Validate the positive whole-number Brickset gap client-side and
keep loading, retry and inline error states. Add Settings to the nav with its
own active state.

## Other patterns

- Svelte 5 runes (`$state`, `$derived`, `$effect`).
- A component test (`components/PriceOverview.test.ts`,
  `components/BulkImportModal.test.ts`, `routes/Collection.test.ts`) needs
  two things the unit tests never did: `svelte` resolved to its browser build —
  `vitest.config.ts` sets `resolve.conditions: ["browser"]`, without which
  `mount()` reports "not available on the server" — and a `window.matchMedia`
  stub, because jsdom has none and any dialog reading `prefers-reduced-motion`
  throws without it.
- Money is integer cents. Format with `euro` / `euroCompact` and parse input with
  `parseEuroToCents` (both in `src/lib/format.ts`) — never `parseFloat` on a
  display string. `.price` is the UI sans with `tabular-nums` (not monospace),
  so values align in columns without looking detached from their labels; set
  numbers keep `font-mono` as identifiers.
- Copy is literal English. This app is English-only by design; adding an i18n
  layer is a product decision, not a refactor.
- Run `npm run check` before considering frontend work done — it must report
  **0 errors and 0 warnings**. It reads its preprocessor from `svelte.config.js`;
  do not delete that file, or every component reports a bogus config error.
- `svelte-check` and Vitest each need their own config: `vite.config.ts` (no
  `test` key) and `vitest.config.ts`. A `test` key in the Vite config makes
  svelte-check fail on the config before it reaches a component.
