<script lang="ts">
  import { link } from "../lib/router";
  import { kits, parts, stats, themes } from "../lib/stores";
  import { count, euro, euroCompact } from "../lib/format";
  import { conditionClasses, conditionLabel, filterKits } from "../lib/collection";
  import KitFormModal from "../components/KitFormModal.svelte";
  import BulkImportModal from "../components/BulkImportModal.svelte";
  import SetThumb from "../components/SetThumb.svelte";

  // The home screen: every kit you own, searchable and sortable. Filtering runs
  // in the client over the full list, so typing is instant and there is no
  // request per keystroke.
  let search = $state("");
  let theme = $state("");
  let sort = $state("set");
  let showForm = $state(false);
  let showImport = $state(false);

  const visible = $derived(filterKits($kits, { search, theme, sort }));
  const hasFilters = $derived(search.trim() !== "" || theme !== "");
  const ownedTotal = $derived($kits.reduce((sum, kit) => sum + kit.owned_count, 0));
</script>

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
