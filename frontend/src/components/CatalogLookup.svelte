<script lang="ts">
  import { ApiError, api, encodeSetNumber } from "../lib/api";
  import type { CatalogSet } from "../lib/types";

  // "Fetch from BrickLink" for the kit form.
  //
  // Deliberately a single button rather than an automatic lookup on blur: every
  // call spends a rate-limited request, and a collector typing "1030" on the way
  // to "10305" should not fire five of them.
  let {
    setNumber,
    disabled = false,
    onapply,
  }: {
    /** The set number currently typed in the form. */
    setNumber: string;
    disabled?: boolean;
    /** Hand the catalog result to the form. The form decides what to overwrite. */
    onapply: (result: CatalogSet) => void;
  } = $props();

  let busy = $state(false);
  let error = $state("");
  let result = $state<CatalogSet | null>(null);
  let showParts = $state(false);

  const canFetch = $derived(setNumber.trim().length > 0 && !disabled);

  async function lookup(refresh = false) {
    if (busy || !canFetch) return;
    busy = true;
    error = "";
    result = null;
    try {
      const query = refresh ? "?refresh=true" : "";
      const found = await api.get<CatalogSet>(
        `/catalog/set/${encodeSetNumber(setNumber)}${query}`,
      );
      result = found;
    } catch (err) {
      error = err instanceof ApiError ? err.message : "The catalog lookup failed.";
    } finally {
      busy = false;
    }
  }

  function apply() {
    if (!result) return;
    onapply(result);
    result = null;
  }
</script>

<div class="rounded-stud border-2 border-dashed border-plate bg-stud/60 p-3">
  <div class="flex flex-wrap items-center gap-2">
    <button
      type="button"
      class="btn-ghost min-h-[38px] px-3 py-1.5 text-xs"
      disabled={busy || !canFetch}
      onclick={() => lookup()}
    >
      {#if busy}
        Looking up…
      {:else}
        <svg viewBox="0 0 24 24" class="h-3.5 w-3.5" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
          <circle cx="11" cy="11" r="7" />
          <path d="m16 16 4.5 4.5" stroke-linecap="round" />
        </svg>
        Fetch from BrickLink
      {/if}
    </button>
    <p class="text-xs text-steel">
      {#if !canFetch}
        Enter a set number first.
      {:else}
        Fills the name, pieces, minifigs and year from the BrickLink catalog.
      {/if}
    </p>
  </div>

  {#if error}
    <div class="mt-2 flex items-start gap-2 rounded-stud border-2 border-brick/30 bg-brick/8 px-3 py-2">
      <p class="text-xs font-semibold text-brick" role="alert">{error}</p>
      <!-- A failure is not always final: BrickLink being briefly down is worth
           one retry, and the button below is cheaper than closing the form. -->
      <button
        type="button"
        class="ml-auto shrink-0 text-xs font-semibold text-brick underline"
        onclick={() => lookup()}
      >
        Retry
      </button>
    </div>
  {/if}

  {#if result}
    <div class="mt-3 rounded-stud border-2 border-condSealed/35 bg-white p-3">
      <p class="text-xs font-bold tracking-wide text-condSealed uppercase">
        Found on BrickLink
        {#if result.from_cache}
          <!-- Say so plainly: the number of rate-limited requests used matters to
               a collector who is adding a shelf of sets. -->
          <span class="ml-1 font-semibold normal-case text-steel">(from cache)</span>
        {/if}
      </p>
      <p class="mt-0.5 text-sm font-semibold text-night">
        {result.kit.set_number} · {result.kit.name}
      </p>
      <p class="text-xs text-steel">
        {result.category_name || "No category"}{result.kit.release_year ? ` · ${result.kit.release_year}` : ""} ·
        {result.piece_count.toLocaleString()} pieces ·
        {result.minifig_count.toLocaleString()} minifigs ·
        {result.distinct_parts.toLocaleString()} distinct lines
      </p>

      <div class="mt-2 flex flex-wrap items-center gap-2">
        <button type="button" class="btn-primary min-h-[36px] px-3 py-1 text-xs" onclick={apply}>
          Use these details
        </button>
        <button
          type="button"
          class="btn-ghost min-h-[36px] px-3 py-1 text-xs"
          onclick={() => (showParts = !showParts)}
        >
          {showParts ? "Hide" : "Show"} parts
        </button>
        <button
          type="button"
          class="text-xs font-semibold text-steel underline hover:text-brick"
          disabled={busy}
          onclick={() => lookup(true)}
          title="Ask BrickLink again instead of using the cached answer"
        >
          Refresh
        </button>
      </div>

      {#if showParts}
        <!-- The breakdown is capped: a 9,000-piece set has hundreds of lines and
             the form is not a parts browser. -->
        <ul class="mt-2 max-h-56 space-y-0.5 overflow-y-auto border-t border-plate pt-2">
          {#each result.parts.slice(0, 60) as part (part.kind + part.part_number + part.color)}
            <li class="flex items-baseline gap-2 text-xs">
              <span class="price w-10 shrink-0 text-right font-semibold text-steel">{part.quantity}×</span>
              <span class="truncate text-night" title={part.name}>{part.name}</span>
              {#if part.color}<span class="shrink-0 text-steel">{part.color}</span>{/if}
            </li>
          {/each}
        </ul>
        {#if result.parts.length > 60}
          <p class="mt-1 text-xs text-steel">
            Showing the 60 biggest of {result.parts.length} lines.
          </p>
        {/if}
      {/if}
    </div>
  {/if}
</div>
