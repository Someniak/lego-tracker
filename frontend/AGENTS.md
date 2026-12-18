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

- The collection (kits, parts, stats, themes) lives in `src/lib/stores.ts` and is
  loaded by one `refresh()`. After any mutation, call `refresh()` rather than
  patching the stores: the totals are computed by the backend, and recomputing
  them in the client is how a dashboard drifts from its list.
- The one exception is the parts +/- stepper, which patches its own row so the
  list does not re-order under the user's finger mid-tap; it still refetches
  `/stats` so the dashboard stays true.
- HTTP goes through the `api` wrapper in `src/lib/api.ts`. On error show
  `err.message`; branch on `err.code`.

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
- **Images come from our own origin** (`/api/catalog/image/set/<number>`), never a
  hotlinked CDN URL. The backend stores the bytes. The route requires the normal
  same-origin session (the `<img>` request carries the cookie) and serves only
  raster image types with `nosniff`.
- **A failure is recoverable in place.** The error box carries a Retry button
  rather than closing the form: the catalog being down should not cost the user
  the fields they already typed.

## Pictures

`SetThumb.svelte` is the one place a set picture is rendered, used by the
collection grid/list and the kit page. Two rules:

- **Always build the URL with `setImagePath` / `partImagePath`** from `lib/api.ts`,
  never by concatenating. `setImagePath` normalises `10305` to `10305-1`; every
  CDN keys on the variant form, and the bare number 404s on two of the three — so
  skipping it costs two wasted requests *and* stores a second, permanently-missed
  cache row for the same box.
- **A missing picture is normal.** Many sets and most parts have no render, so a
  miss falls back to a brick glyph and is remembered, rather than showing a
  broken-image icon or re-requesting on every render.

## The price tool

`components/PriceModal.svelte` is the **Current prices** popup, opened from the
Collection **Actions** menu (there is no standalone Prices route/tab), and
`src/lib/pricing.ts` holds the rules it uses. Things there are deliberate:

- **Opening it must never spend a request.** `GET /api/pricing` answers from the
  price cache; the popup only calls the full-rescan POST when the user presses a
  button. Do not add an on-open rescan; the **Update prices** action is the
  explicit opt-in that opens it with `autostart`.
- **The popup is a summary, not a second collection table.** It shows the
  headline cards, coverage caption, source panel, update/progress status and
  report. Per-set New/Used values and Worth now live in the Collection list and
  kit detail; do not re-add the old per-set table/search/sort/row-rescan to the
  popup.
- **A full rescan gets its own timeout.** `api.post` aborts at 30 s, which is right
  for a page read and wrong for one fetch per set. Use `requestWithTimeout`
  (2 minutes) for `/pricing/refresh`, or the button strands mid-run.
- **Scan progress is live, not simulated.** While the full rescan POST is in
  flight, poll `GET /api/pricing/refresh-status` (~600 ms) for the owner-scoped
  `running/total/completed/refreshed/unpriced/failed/current_set` counts. Show
  an indeterminate bar while preparing and a determinate one once `total > 0`,
  name the current set and counts, keep the modal open while running, and cancel
  the poll timer on completion. Refresh the stores after a scan because rescan
  data feeds collection worth.
- **A missing price is `null`, never 0.** Render `—` and let `estimateCaption` say
  how many sets the estimate covers. A zero would read as "worthless".
- **Every headline names its source, per condition.** Never hard-code a source name or label table. Each `SourceValue` carries the provider-supplied dynamic id and display label, and sealed/opened are averaged over different sets of sources, so a single label for both would be wrong; `sourceNames` uses the labels, and the source panel shows each source's set count.
- **A percentage is `null`, not `0`, when there is no base.** Use `signedPct` / `gainLine`; `0%` beside a real euro movement would read as "unchanged".
- **A stale quote is shown, not hidden.** Label it. The last number a source gave
  is better than a blank, and the label is what makes it honest.
- **Never build a Tailwind class by concatenation.** `DELTA_CLASSES` exists because
  the source scan cannot see a runtime string; a composed class silently renders
  unstyled.

## Other patterns

- Svelte 5 runes (`$state`, `$derived`, `$effect`).
- A component test (`components/PriceModal.test.ts`,
  `components/BulkImportModal.test.ts`, `routes/Collection.test.ts`) needs
  two things the unit tests never did: `svelte` resolved to its browser build —
  `vitest.config.ts` sets `resolve.conditions: ["browser"]`, without which
  `mount()` reports "not available on the server" — and a `window.matchMedia`
  stub, because jsdom has none and any dialog reading `prefers-reduced-motion`
  throws without it.
- Money is integer cents. Format with `euro` / `euroCompact` and parse input with
  `parseEuroToCents` (both in `src/lib/format.ts`) — never `parseFloat` on a
  display string.
- Copy is literal English. This app is English-only by design; adding an i18n
  layer is a product decision, not a refactor.
- Run `npm run check` before considering frontend work done — it must report
  **0 errors and 0 warnings**. It reads its preprocessor from `svelte.config.js`;
  do not delete that file, or every component reports a bogus config error.
- `svelte-check` and Vitest each need their own config: `vite.config.ts` (no
  `test` key) and `vitest.config.ts`. A `test` key in the Vite config makes
  svelte-check fail on the config before it reaches a component.
