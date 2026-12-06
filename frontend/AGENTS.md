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
  hotlinked CDN URL. The backend stores the bytes.
- **A failure is recoverable in place.** The error box carries a Retry button
  rather than closing the form: the catalog being down should not cost the user
  the fields they already typed.

## Pictures

`SetThumb.svelte` is the one place a set picture is rendered, used by the
collection grid and the kit page. Two rules:

- **Always build the URL with `setImagePath` / `partImagePath`** from `lib/api.ts`,
  never by concatenating. `setImagePath` normalises `10305` to `10305-1`; every
  CDN keys on the variant form, and the bare number 404s on two of the three — so
  skipping it costs two wasted requests *and* stores a second, permanently-missed
  cache row for the same box.
- **A missing picture is normal.** Many sets and most parts have no render, so a
  miss falls back to a brick glyph and is remembered, rather than showing a
  broken-image icon or re-requesting on every render.

## Other patterns

- Svelte 5 runes (`$state`, `$derived`, `$effect`).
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
