<script lang="ts">
  import { ApiError, requestWithTimeout } from "../lib/api";
  import { link } from "../lib/router";
  import { flash, kits, refresh, stats, themes } from "../lib/stores";
  import { count, euro, euroCompact, shortDate } from "../lib/format";
  import { filterKits, ownedValueChange } from "../lib/collection";
  import KitFormModal from "../components/KitFormModal.svelte";
  import BulkImportModal from "../components/BulkImportModal.svelte";
  import ConditionTags from "../components/ConditionTags.svelte";
  import PriceScanStatus from "../components/PriceScanStatus.svelte";
  import SetThumb from "../components/SetThumb.svelte";
  import ValueChangeBadge from "../components/ValueChangeBadge.svelte";
  import { priceScan, rescanAll } from "../lib/priceScan";
  import type { RefreshExistingReport } from "../lib/types";

  // The home screen: every kit you own, searchable and sortable. Filtering runs
  // in the client over the full list, so typing is instant and there is no
  // request per keystroke.
  type ViewMode = "grid" | "list";

  function savedView(): ViewMode {
    try {
      return localStorage.getItem("lego-collection-view") === "list" ? "list" : "grid";
    } catch {
      return "grid";
    }
  }

  let search = $state("");
  let theme = $state("");
  let sort = $state("set");
  let view = $state<ViewMode>(savedView());
  let showForm = $state(false);
  let showImport = $state(false);
  let entriesBusy = $state(false);
  let actionsOpen = $state(false);
  let actionsWrap = $state<HTMLDivElement>();
  let actionsButton = $state<HTMLButtonElement>();

  function closeActions(restoreFocus = false) {
    actionsOpen = false;
    if (restoreFocus) actionsButton?.focus();
  }

  function onWindowClick(event: MouseEvent) {
    if (actionsOpen && actionsWrap && !actionsWrap.contains(event.target as Node)) {
      actionsOpen = false;
    }
  }

  function onWindowKey(event: KeyboardEvent) {
    if (actionsOpen && event.key === "Escape") {
      event.preventDefault();
      closeActions(true);
    }
  }

  function startPriceRescan() {
    actionsOpen = false;
    void rescanAll();
  }

  async function updateExistingEntries() {
    if (entriesBusy) return;
    actionsOpen = false;
    entriesBusy = true;
    try {
      const report = await requestWithTimeout<RefreshExistingReport>(
        "/catalog/refresh-existing",
        "POST",
        300_000,
      );
      await refresh();
      const clean = report.failed.length === 0;
      const parts = [
        `Updated ${count(report.updated)} of ${count(report.total)} set${report.total === 1 ? "" : "s"}`,
      ];
      if (report.unchanged > 0) parts.push(`${count(report.unchanged)} already up to date`);
      if (report.failed.length > 0) parts.push(`${count(report.failed.length)} failed`);
      flash(parts.join(" · "), clean ? "ok" : "err");
    } catch (err) {
      flash(err instanceof ApiError ? err.message : "Could not update existing entries.", "err");
    } finally {
      entriesBusy = false;
    }
  }

  const visible = $derived(filterKits($kits, { search, theme, sort }));
  const hasFilters = $derived(search.trim() !== "" || theme !== "");
  const ownedTotal = $derived($kits.reduce((sum, kit) => sum + kit.owned_count, 0));

  function setView(next: ViewMode) {
    view = next;
    try {
      localStorage.setItem("lego-collection-view", next);
    } catch {
      // Private mode / storage disabled: the toggle still works for this visit.
    }
  }
</script>

<svelte:window onclick={onWindowClick} onkeydown={onWindowKey} />

<div class="flex flex-wrap items-end justify-between gap-3">
  <div>
    <h1 class="text-3xl text-brick">Collection</h1>
    <p class="mt-0.5 text-sm text-steel">
      {#if $kits.length === 0}
        Nothing here yet — add the first kit you own.
      {:else}
        {count(ownedTotal)} set{ownedTotal === 1 ? "" : "s"}
        {#if ownedTotal !== $kits.length}
          · {count($kits.length)} unique set numbers
        {/if}
        · {count($stats?.kit_pieces ?? 0)} pieces in kits
      {/if}
    </p>
  </div>
  <div class="flex flex-wrap items-center gap-2">
    {#if $kits.length > 0}
      <div class="relative" bind:this={actionsWrap}>
        <button
          type="button"
          bind:this={actionsButton}
          class="btn-ghost"
          aria-haspopup="menu"
          aria-expanded={actionsOpen}
          onclick={() => (actionsOpen = !actionsOpen)}
        >
          Actions
          <svg
            viewBox="0 0 24 24"
            class="h-3.5 w-3.5 transition-transform {actionsOpen ? 'rotate-180' : ''}"
            fill="none"
            stroke="currentColor"
            stroke-width="2.5"
            aria-hidden="true"
          >
            <path d="m6 9 6 6 6-6" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
        </button>

        {#if actionsOpen}
          <div
            class="absolute right-0 z-30 mt-2 w-56 rounded-stud border-2 border-plate bg-white p-1.5 shadow-crisp"
            role="menu"
            aria-label="Collection actions"
          >
            <!-- A plain link, not `api.get`: the endpoint answers with a file,
                 and the browser's own download handling is the shortest path to
                 the Downloads folder. No `download` attribute on purpose — it
                 would name the file `export.xlsx` and throw away the date-stamped
                 name the backend sends in Content-Disposition. No `use:link`
                 either, which would SPA-route it. -->
            <a
              href="/api/export.xlsx"
              role="menuitem"
              class="flex w-full items-center gap-2.5 rounded-stud px-2.5 py-2 text-sm font-medium text-night transition hover:bg-stud/70"
              onclick={() => (actionsOpen = false)}
            >
              <svg
                viewBox="0 0 24 24"
                class="h-4 w-4 shrink-0 text-steel"
                fill="none"
                stroke="currentColor"
                stroke-width="2"
                aria-hidden="true"
              >
                <path d="M12 3v12" stroke-linecap="round" />
                <path d="m7 11 5 5 5-5" stroke-linecap="round" stroke-linejoin="round" />
                <path d="M4 20h16" stroke-linecap="round" />
              </svg>
              Export to Excel
            </a>

            <button
              type="button"
              role="menuitem"
              class="flex w-full items-center gap-2.5 rounded-stud px-2.5 py-2 text-left text-sm font-medium text-night transition hover:bg-stud/70 disabled:pointer-events-none disabled:opacity-50"
              disabled={entriesBusy || $priceScan.scanning}
              onclick={updateExistingEntries}
            >
              <svg
                viewBox="0 0 24 24"
                class="h-4 w-4 shrink-0 text-steel {entriesBusy ? 'animate-spin motion-reduce:animate-none' : ''}"
                fill="none"
                stroke="currentColor"
                stroke-width="2"
                aria-hidden="true"
              >
                <path d="M20 11a8 8 0 1 0-2.3 6.3" stroke-linecap="round" />
                <path d="M20 5v6h-6" stroke-linecap="round" stroke-linejoin="round" />
              </svg>
              {entriesBusy ? "Updating entries…" : "Update existing entries"}
            </button>

            <button
              type="button"
              role="menuitem"
              class="flex w-full items-center gap-2.5 rounded-stud px-2.5 py-2 text-left text-sm font-medium text-night transition hover:bg-stud/70 disabled:pointer-events-none disabled:opacity-50"
              disabled={$priceScan.scanning || entriesBusy}
              onclick={startPriceRescan}
            >
              <svg
                viewBox="0 0 24 24"
                class="h-4 w-4 shrink-0 text-steel {$priceScan.scanning ? 'animate-spin motion-reduce:animate-none' : ''}"
                fill="none"
                stroke="currentColor"
                stroke-width="2"
                aria-hidden="true"
              >
                <path d="M20 11a8 8 0 1 0-2.3 6.3" stroke-linecap="round" />
                <path d="M20 5v6h-6" stroke-linecap="round" stroke-linejoin="round" />
              </svg>
              {$priceScan.scanning ? "Updating prices…" : "Update prices"}
            </button>
          </div>
        {/if}
      </div>
    {/if}
    <!-- Importing a list is the other way a collection starts: a haul, a wish
         list, a spreadsheet column. Secondary to "Add kit", which is the one-off. -->
    <button class="btn-ghost" onclick={() => (showImport = true)}>
      <svg viewBox="0 0 24 24" class="h-4 w-4" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true">
        <path d="M4 7h10M4 12h10M4 17h7" stroke-linecap="round" />
        <path d="M18 12v6M15 15h6" stroke-linecap="round" />
      </svg>
      Import sets
    </button>
    <button class="btn-primary" onclick={() => (showForm = true)}>
      <svg viewBox="0 0 24 24" class="h-4 w-4" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true">
        <path d="M12 5v14M5 12h14" stroke-linecap="round" />
      </svg>
      Add kit
    </button>
  </div>
</div>

{#if $priceScan.scanning || $priceScan.error || $priceScan.report}
  <div class="mt-4">
    <PriceScanStatus />
  </div>
{/if}

<!-- Search + filters. One row on wide screens, wrapping on a phone. -->
<div class="mt-4 flex flex-wrap items-center gap-2">
  <div class="relative min-w-[12rem] flex-1">
    <label class="sr-only" for="kit-search">Search your collection</label>
    <input
      id="kit-search"
      type="search"
      class="field pl-9"
      bind:value={search}
      placeholder="Search by name, set number or theme…"
      autocomplete="off"
    />
    <svg
      viewBox="0 0 24 24"
      class="pointer-events-none absolute top-1/2 left-3 h-4 w-4 -translate-y-1/2 text-steel"
      fill="none"
      stroke="currentColor"
      stroke-width="2"
      aria-hidden="true"
    >
      <circle cx="11" cy="11" r="7" />
      <path d="m16 16 4.5 4.5" stroke-linecap="round" />
    </svg>
    {#if search}
      <button
        class="absolute top-1/2 right-1 -translate-y-1/2 rounded-stud px-2 py-1 text-xs font-semibold text-steel hover:text-brick"
        onclick={() => (search = "")}
      >
        Clear
      </button>
    {/if}
  </div>

  <label class="sr-only" for="kit-sort">Sort by</label>
  <select id="kit-sort" class="field w-auto" bind:value={sort}>
    <option value="set">Set number</option>
    <option value="name">Name</option>
    <option value="pieces">Pieces owned</option>
    <option value="value">Value</option>
    <option value="recent">Recently added</option>
  </select>

  <div
    class="inline-flex overflow-hidden rounded-stud border-2 border-plate bg-white"
    role="group"
    aria-label="Collection layout"
  >
    <button
      type="button"
      class="inline-flex min-h-[44px] items-center justify-center gap-1.5 px-3 text-xs font-semibold transition
             {view === 'grid' ? 'bg-brick text-white' : 'text-steel hover:bg-plate/30'}"
      aria-label="Grid view"
      aria-pressed={view === "grid"}
      title="Grid view"
      onclick={() => setView("grid")}
    >
      <svg viewBox="0 0 24 24" class="h-4 w-4" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
        <rect x="4" y="4" width="6" height="6" rx="1" />
        <rect x="14" y="4" width="6" height="6" rx="1" />
        <rect x="4" y="14" width="6" height="6" rx="1" />
        <rect x="14" y="14" width="6" height="6" rx="1" />
      </svg>
      <span class="hidden sm:inline">Grid</span>
    </button>
    <button
      type="button"
      class="inline-flex min-h-[44px] items-center justify-center gap-1.5 border-l-2 border-plate px-3 text-xs font-semibold transition
             {view === 'list' ? 'bg-brick text-white' : 'text-steel hover:bg-plate/30'}"
      aria-label="List view"
      aria-pressed={view === "list"}
      title="List view"
      onclick={() => setView("list")}
    >
      <svg viewBox="0 0 24 24" class="h-4 w-4" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
        <path d="M4 6h16M4 12h16M4 18h16" stroke-linecap="round" />
      </svg>
      <span class="hidden sm:inline">List</span>
    </button>
  </div>
</div>

{#if $themes.length > 1}
  <div class="mt-3 flex flex-wrap gap-1.5" role="group" aria-label="Filter by theme">
    <button
      class="rounded-stud border-2 px-2.5 py-1 text-xs font-semibold transition
             {theme === '' ? 'border-brick bg-brick text-white' : 'border-plate bg-white text-steel hover:border-steel/40'}"
      onclick={() => (theme = "")}
    >
      All themes
    </button>
    {#each $themes as option (option)}
      <button
        class="rounded-stud border-2 px-2.5 py-1 text-xs font-semibold transition
               {theme === option ? 'border-brick bg-brick text-white' : 'border-plate bg-white text-steel hover:border-steel/40'}"
        aria-pressed={theme === option}
        onclick={() => (theme = theme === option ? "" : option)}
      >
        {option}
      </button>
    {/each}
  </div>
{/if}

{#if $kits.length === 0}
  <!-- Empty state that teaches the model: a kit is the set, a copy is the box. -->
  <div class="card mt-5 text-center">
    <span class="mx-auto mb-3 flex h-12 w-12 items-center justify-center rounded-stud bg-plate/60 text-steel" aria-hidden="true">
      <svg viewBox="0 0 24 24" class="h-7 w-7" fill="currentColor">
        <rect x="2" y="9" width="20" height="12" rx="1" />
        <rect x="5" y="4" width="5" height="5" rx="1" />
        <rect x="14" y="4" width="5" height="5" rx="1" />
      </svg>
    </span>
    <h2 class="text-lg">Your collection starts with one set</h2>
    <p class="mx-auto mt-1 max-w-md text-sm text-steel">
      Add a kit with its piece count and retail price, then record the copies you own —
      what you paid and what they are worth now. The totals follow automatically.
    </p>
    <button class="btn-primary mt-4" onclick={() => (showForm = true)}>Add your first kit</button>
    <p class="mt-3 text-xs text-steel">
      Bought a haul? You can
      <button
        type="button"
        class="font-semibold text-brick underline"
        onclick={() => (showImport = true)}
      >
        paste a list of set numbers
      </button>
      instead.
    </p>
  </div>
{:else if visible.length === 0}
  <div class="card mt-5 text-center">
    <p class="text-sm text-steel">No kit matches those filters.</p>
    {#if hasFilters}
      <button
        class="btn-ghost mt-3"
        onclick={() => {
          search = "";
          theme = "";
        }}
      >
        Clear filters
      </button>
    {/if}
  </div>
{:else}
  {#if view === "grid"}
  <div class="mt-5 grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
    {#each visible as kit (kit.id)}
      {@const valueChange = ownedValueChange(kit)}
      <a
        href="/kit/{kit.id}"
        use:link
        class="group block rounded-stud border-2 border-plate bg-white p-4 shadow-crisp transition
               hover:border-brick/50 hover:shadow-crisp-sm"
      >
        <!-- The box picture leads: a collector recognises a set by sight, and
             this is the one view where every set is side by side. -->
        <div class="mb-3">
          <SetThumb setNumber={kit.set_number} name={kit.name} />
        </div>

        <div class="flex items-start justify-between gap-2">
          <div class="min-w-0">
            <p class="font-mono text-xs font-bold text-brick">{kit.set_number}</p>
            <h2 class="truncate text-base leading-snug font-semibold text-night" title={kit.name}>{kit.name}</h2>
            <p class="mt-0.5 truncate text-xs text-steel">
              {kit.theme || "No theme"}{kit.release_year ? ` · ${kit.release_year}` : ""}
            </p>
          </div>
          <div class="flex max-w-[55%] shrink-0 justify-end">
            <ConditionTags conditions={kit.conditions} ownedCount={kit.owned_count} />
          </div>
        </div>

        <dl class="mt-3 grid grid-cols-2 gap-2 border-t border-plate pt-3">
          <div>
            <dt class="text-[0.65rem] font-semibold tracking-wide text-steel uppercase">Pieces</dt>
            <dd class="price text-sm font-semibold text-night">{count(kit.owned_pieces)}</dd>
          </div>
          <div>
            <dt class="text-[0.65rem] font-semibold tracking-wide text-steel uppercase">Copies</dt>
            <dd class="price text-sm font-semibold text-night">{count(kit.owned_count)}</dd>
          </div>
          <div class="col-span-2 border-t border-plate pt-2">
            <dt class="text-[0.65rem] font-semibold tracking-wide text-steel uppercase">Total value</dt>
            <dd class="mt-1 flex flex-wrap items-center gap-1.5 text-sm font-semibold text-night">
              {#if kit.owned_value_cents > 0}
                <span class="price">{euroCompact(kit.owned_value_cents)}</span>
                <ValueChangeBadge change={valueChange} />
              {:else}
                <span class="price">—</span>
              {/if}
            </dd>
          </div>
        </dl>
      </a>
    {/each}
  </div>
{:else}
  <!-- Dense list: every kit fact in one scan-friendly row. On a phone/tablet the
       metrics wrap into a compact grid; from xl it becomes a table-like row. -->
  <div class="mt-5 overflow-hidden rounded-stud border-2 border-plate bg-white shadow-crisp">
    <div
      class="hidden gap-3 border-b-2 border-plate bg-stud px-4 py-2 xl:grid xl:grid-cols-[minmax(0,1fr)_10rem_25rem]"
    >
      <span class="section-title">Set</span>
      <span class="section-title">Condition</span>
      <span class="section-title">Value</span>
    </div>

    <ul class="divide-y divide-plate">
      {#each visible as kit (kit.id)}
        {@const valueChange = ownedValueChange(kit)}
        <li>
          <a
            href="/kit/{kit.id}"
            use:link
            class="grid grid-cols-1 gap-3 px-4 py-4 transition-colors hover:bg-stud/60
                   xl:grid-cols-[minmax(0,1fr)_10rem_25rem] xl:items-center xl:gap-3"
          >
            <div class="col-span-full flex min-w-0 items-start gap-3 xl:col-span-1 xl:items-center">
              <SetThumb setNumber={kit.set_number} name={kit.name} size="row" alt={false} />
              <div class="min-w-0">
                <div class="flex min-w-0 flex-wrap items-baseline gap-x-2">
                  <span class="font-mono text-xs font-bold text-brick">{kit.set_number}</span>
                  <h2 class="min-w-0 truncate text-sm leading-snug font-semibold text-night" title={kit.name}>
                    {kit.name}
                  </h2>
                </div>
                <p class="mt-0.5 text-xs text-steel">
                  {kit.theme || "No theme"}{kit.release_year ? ` · ${kit.release_year}` : ""} ·
                  {count(kit.minifig_count)} minifigs · {count(kit.piece_count)} pieces/set
                </p>
                {#if kit.notes}
                  <p class="mt-1 line-clamp-2 text-xs text-night/70">{kit.notes}</p>
                {/if}
              </div>
            </div>

            <div class="min-w-0">
              <p class="text-[0.65rem] font-semibold tracking-wide text-steel uppercase xl:hidden">Condition</p>
              <ConditionTags conditions={kit.conditions} ownedCount={kit.owned_count} />
            </div>

            <div class="min-w-0">
              <p class="text-[0.65rem] font-semibold tracking-wide text-steel uppercase xl:hidden">Value</p>
              <p class="flex flex-wrap items-baseline gap-x-2 gap-y-0.5 leading-5">
                <span class="inline-flex flex-wrap items-baseline gap-x-1.5 leading-5">
                  <span class="sr-only">Total value</span>
                  <span class="price text-base leading-5 font-bold text-night">
                    {kit.owned_value_cents > 0 ? euro(kit.owned_value_cents) : "—"}
                  </span>
                  {#if kit.owned_value_cents > 0}
                    <ValueChangeBadge change={valueChange} />
                  {/if}
                </span>
                <span class="text-xs leading-5 whitespace-nowrap text-steel">
                  Paid <span class="price text-night">{kit.paid_known ? euro(kit.spent_cents) : "—"}</span>
                  {#if kit.retail_price_cents > 0 && kit.retail_price_cents !== kit.spent_cents}
                    <span class="mx-1 text-plate" aria-hidden="true">·</span>
                    Retail price <span class="price text-night">{euro(kit.retail_price_cents)}</span>
                  {/if}
                </span>
              </p>
              {#if kit.market_new_cents !== null || kit.market_used_cents !== null}
                <p class="mt-0.5 text-[0.7rem] leading-5 text-steel">
                  Market New <span class="price text-night">{euro(kit.market_new_cents)}</span>
                  <span class="mx-0.5 text-plate" aria-hidden="true">·</span>
                  Used <span class="price text-night">{euro(kit.market_used_cents)}</span>
                  {#if kit.market_fetched_at}
                    <span class="whitespace-nowrap">
                      <span class="mx-0.5 text-plate" aria-hidden="true">·</span>
                      Last updated {shortDate(kit.market_fetched_at)}{kit.market_is_stale ? " · stale" : ""}
                    </span>
                  {/if}
                </p>
              {/if}
            </div>
          </a>
        </li>
      {/each}
    </ul>
  </div>
  {/if}

  <!-- The footer totals restate what the dashboard computes, so the list and the
       dashboard can never quietly disagree. -->
  <p class="mt-4 text-center text-xs text-steel">
    Showing {count(visible.length)} of {count($kits.length)} sets ·
    {euro($stats?.total_value_cents ?? 0)} total collection worth
  </p>
{/if}

<KitFormModal open={showForm} kit={null} onclose={() => (showForm = false)} />
<BulkImportModal open={showImport} onclose={() => (showImport = false)} />

<!-- Shared suggestions, populated from what is already in the collection. -->
<datalist id="theme-suggestions">
  {#each $themes as option (option)}
    <option value={option}></option>
  {/each}
</datalist>
