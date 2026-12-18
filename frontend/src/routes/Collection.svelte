<script lang="ts">
  import { link } from "../lib/router";
  import { kits, parts, stats, themes } from "../lib/stores";
  import { count, euro, euroCompact, shortDate } from "../lib/format";
  import { conditionClasses, conditionLabel, filterKits } from "../lib/collection";
  import KitFormModal from "../components/KitFormModal.svelte";
  import BulkImportModal from "../components/BulkImportModal.svelte";
  import PriceModal from "../components/PriceModal.svelte";
  import SetThumb from "../components/SetThumb.svelte";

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
  let actionsOpen = $state(false);
  let actionsWrap = $state<HTMLDivElement>();
  let priceDialog = $state<{ open: boolean; autostart: boolean }>({
    open: false,
    autostart: false,
  });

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

  function openPrices(startScan: boolean) {
    actionsOpen = false;
    priceDialog = { open: true, autostart: startScan };
  }

  function closePrices() {
    priceDialog = { open: false, autostart: false };
  }

  function onWindowClick(event: MouseEvent) {
    if (actionsOpen && actionsWrap && !actionsWrap.contains(event.target as Node)) {
      actionsOpen = false;
    }
  }

  function onWindowKey(event: KeyboardEvent) {
    if (actionsOpen && event.key === "Escape") actionsOpen = false;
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
        {count($kits.length)} set{$kits.length === 1 ? "" : "s"} ·
        {count(ownedTotal)} box{ownedTotal === 1 ? "" : "es"} ·
        {count($stats?.kit_pieces ?? 0)} pieces in kits
      {/if}
    </p>
  </div>
  <div class="flex flex-wrap items-center gap-2">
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

    <!-- Collection-level actions that do not deserve their own nav section. -->
    <div class="relative" bind:this={actionsWrap}>
      <button
        type="button"
        class="btn-ghost"
        aria-haspopup="menu"
        aria-expanded={actionsOpen}
        onclick={() => (actionsOpen = !actionsOpen)}
      >
        <svg viewBox="0 0 24 24" class="h-4 w-4" fill="currentColor" aria-hidden="true">
          <circle cx="5" cy="12" r="1.5" />
          <circle cx="12" cy="12" r="1.5" />
          <circle cx="19" cy="12" r="1.5" />
        </svg>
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
          class="absolute right-0 z-30 mt-2 w-72 rounded-stud border-2 border-plate bg-white p-1.5 shadow-crisp"
          role="menu"
          aria-label="Collection actions"
        >
          <button
            type="button"
            role="menuitem"
            class="flex w-full items-start gap-3 rounded-stud px-2.5 py-2 text-left transition hover:bg-stud/70"
            onclick={() => openPrices(false)}
          >
            <svg
              viewBox="0 0 24 24"
              class="mt-0.5 h-4 w-4 shrink-0 text-brick"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              aria-hidden="true"
            >
              <path d="M20 12 12 20 4 12V4h8l8 8Z" stroke-linejoin="round" />
              <circle cx="9" cy="9" r="1.25" />
            </svg>
            <span class="min-w-0">
              <span class="block text-sm font-semibold text-night">View current prices</span>
              <span class="mt-0.5 block text-xs text-steel">
                Sealed and opened values, with their sources
              </span>
            </span>
          </button>

          <button
            type="button"
            role="menuitem"
            class="flex w-full items-start gap-3 rounded-stud px-2.5 py-2 text-left transition hover:bg-stud/70 disabled:pointer-events-none disabled:opacity-50"
            disabled={$kits.length === 0}
            title={$kits.length === 0 ? "Add a kit first" : undefined}
            onclick={() => openPrices(true)}
          >
            <svg
              viewBox="0 0 24 24"
              class="mt-0.5 h-4 w-4 shrink-0 text-brick"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              aria-hidden="true"
            >
              <path d="M20 11a8 8 0 1 0-2.3 6.3" stroke-linecap="round" />
              <path d="M20 5v6h-6" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
            <span class="min-w-0">
              <span class="block text-sm font-semibold text-night">Update prices</span>
              <span class="mt-0.5 block text-xs text-steel">
                Rescan every set and watch the progress
              </span>
            </span>
          </button>
        </div>
      {/if}
    </div>
  </div>
</div>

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
          {#if kit.owned_count > 0}
            <span class="tag shrink-0 {conditionClasses(kit.condition)}">
              {conditionLabel(kit.condition)}
            </span>
          {:else}
            <span class="tag shrink-0 border-plate bg-plate/40 text-steel">Not owned</span>
          {/if}
        </div>

        <dl class="mt-3 grid grid-cols-3 gap-2 border-t border-plate pt-3">
          <div>
            <dt class="text-[0.65rem] font-semibold tracking-wide text-steel uppercase">Pieces</dt>
            <dd class="price text-sm font-semibold text-night">
              {count(kit.owned_pieces)}
              {#if kit.owned_count > 0 && kit.piece_count !== kit.owned_pieces}
                <span class="text-xs font-normal text-steel">/{count(kit.piece_count)}</span>
              {/if}
            </dd>
          </div>
          <div>
            <dt class="text-[0.65rem] font-semibold tracking-wide text-steel uppercase">Copies</dt>
            <dd class="price text-sm font-semibold text-night">{count(kit.owned_count)}</dd>
          </div>
          <div>
            <dt class="text-[0.65rem] font-semibold tracking-wide text-steel uppercase">Worth</dt>
            <dd class="price text-sm font-semibold text-night">
              {kit.owned_value_cents > 0 ? euroCompact(kit.owned_value_cents) : "—"}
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
      class="hidden gap-3 border-b-2 border-plate bg-stud px-4 py-2 xl:grid xl:grid-cols-[minmax(0,1fr)_6rem_6.5rem_5.5rem_5.5rem_6rem_8rem]"
    >
      <span class="section-title">Set</span>
      <span class="section-title text-right">Owned</span>
      <span class="section-title">Condition</span>
      <span class="section-title text-right">RRP</span>
      <span class="section-title text-right">Paid</span>
      <span class="section-title text-right">Worth</span>
      <span class="section-title text-right">Market</span>
    </div>

    <ul class="divide-y divide-plate">
      {#each visible as kit (kit.id)}
        <li>
          <a
            href="/kit/{kit.id}"
            use:link
            class="grid grid-cols-2 gap-x-4 gap-y-3 px-4 py-4 transition-colors hover:bg-stud/60
                   xl:grid-cols-[minmax(0,1fr)_6rem_6.5rem_5.5rem_5.5rem_6rem_8rem] xl:items-center xl:gap-3"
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
              <p class="text-[0.65rem] font-semibold tracking-wide text-steel uppercase xl:hidden">Owned</p>
              <p class="price text-sm font-semibold text-night xl:text-right">
                {count(kit.owned_count)}
                <span class="text-xs font-normal text-steel">{kit.owned_count === 1 ? "box" : "boxes"}</span>
              </p>
              <p class="text-xs text-steel xl:text-right">
                <span class="price">{count(kit.owned_pieces)}</span> /
                <span class="price">{count(kit.piece_count)}</span> pcs
              </p>
            </div>

            <div class="min-w-0">
              <p class="text-[0.65rem] font-semibold tracking-wide text-steel uppercase xl:hidden">Condition</p>
              {#if kit.owned_count > 0}
                <span class="tag {conditionClasses(kit.condition)}">{conditionLabel(kit.condition)}</span>
              {:else}
                <span class="tag border-plate bg-plate/40 text-steel">Not owned</span>
              {/if}
            </div>

            <div class="min-w-0">
              <p class="text-[0.65rem] font-semibold tracking-wide text-steel uppercase xl:hidden">RRP</p>
              <p class="price text-sm text-night xl:text-right">
                {kit.retail_price_cents > 0 ? euro(kit.retail_price_cents) : "—"}
              </p>
            </div>

            <div class="min-w-0">
              <p class="text-[0.65rem] font-semibold tracking-wide text-steel uppercase xl:hidden">Paid</p>
              <p class="price text-sm text-night xl:text-right">
                {kit.spent_cents > 0 ? euro(kit.spent_cents) : "—"}
              </p>
            </div>

            <div class="min-w-0">
              <p class="text-[0.65rem] font-semibold tracking-wide text-steel uppercase xl:hidden">Worth</p>
              <p class="price text-sm font-semibold text-night xl:text-right">
                {kit.owned_value_cents > 0 ? euro(kit.owned_value_cents) : "—"}
              </p>
            </div>

            <div class="col-span-2 min-w-0 xl:col-span-1">
              <p class="text-[0.65rem] font-semibold tracking-wide text-steel uppercase xl:hidden">Market</p>
              {#if kit.market_new_cents !== null || kit.market_used_cents !== null}
                <p class="price text-xs font-semibold text-night xl:text-right">
                  New {euro(kit.market_new_cents)}
                </p>
                <p class="price text-xs text-steel xl:text-right">Used {euro(kit.market_used_cents)}</p>
                {#if kit.market_fetched_at}
                  <p class="text-[0.65rem] text-steel xl:text-right">
                    {shortDate(kit.market_fetched_at)}{kit.market_is_stale ? " · stale" : ""}
                  </p>
                {/if}
              {:else}
                <p class="price text-sm text-night xl:text-right">—</p>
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
    {#if ($stats?.parts_value_cents ?? 0) > 0}
      (incl. {euro($stats?.parts_value_cents ?? 0)} in loose parts)
    {/if}
  </p>
{/if}

<KitFormModal open={showForm} kit={null} onclose={() => (showForm = false)} />
<BulkImportModal open={showImport} onclose={() => (showImport = false)} />
<PriceModal open={priceDialog.open} autostart={priceDialog.autostart} onclose={closePrices} />

<!-- Shared suggestions, populated from what is already in the collection. -->
<datalist id="theme-suggestions">
  {#each $themes as option (option)}
    <option value={option}></option>
  {/each}
</datalist>
<datalist id="storage-suggestions">
  {#each [...new Set($parts.map((p) => p.storage_location).filter(Boolean))] as option (option)}
    <option value={option}></option>
  {/each}
</datalist>
