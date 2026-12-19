<script lang="ts">
  import { euro } from "../lib/format";
  import type { CatalogSet } from "../lib/types";
  import SetThumb from "./SetThumb.svelte";

  // The compact catalog match frame shared by the lookup result in step 1 and
  // the read-only summary in step 2. Actions are optional so step 2 can reuse
  // the exact same thumbnail + text frame without Use/Refresh buttons.
  let {
    result,
    actionLabel = "Use these details",
    onaction,
    onrefresh,
    busy = false,
  }: {
    result: CatalogSet;
    actionLabel?: string;
    onaction?: () => void;
    onrefresh?: () => void;
    busy?: boolean;
  } = $props();

  const foundLabel = $derived(
    result.retail_is_estimate
      ? "The catalog's price for this set is an aftermarket estimate."
      : "",
  );
</script>

<div class="rounded-stud border-2 border-condSealed/35 bg-white p-2.5">
  <div class="flex items-start gap-2.5">
    <!-- The picture is still the fastest recognition cue, just a compact thumb. -->
    <SetThumb setNumber={result.kit.set_number} name={result.kit.name} size="compact" />
    <div class="min-w-0 flex-1">
      <p class="text-sm leading-snug font-semibold text-night">
        {result.kit.set_number} · {result.kit.name}
      </p>
      <p class="mt-0.5 text-xs leading-snug text-steel">
        {result.suggested_theme}{result.kit.release_year ? ` · ${result.kit.release_year}` : ""}
        {#if result.piece_count}· {result.piece_count.toLocaleString()} pieces{/if}
        {#if result.minifig_count}· {result.minifig_count} minifigs{/if}
      </p>
      <p class="mt-0.5 text-xs leading-snug text-steel">
        {#if result.suggested_retail_cents !== null}
          Retail price {euro(result.suggested_retail_cents)}
        {:else}
          No retail price on record
        {/if}
        {#if result.market_value_new_cents !== null}
          · new ~{euro(result.market_value_new_cents)}
        {/if}
        {#if result.market_value_used_cents !== null}
          · used ~{euro(result.market_value_used_cents)}
        {/if}
      </p>
      {#if foundLabel}
        <p class="mt-0.5 text-xs leading-snug text-steel">{foundLabel}</p>
      {/if}
    </div>
  </div>

  {#if onaction}
    <div class="mt-2 flex flex-wrap items-center gap-2">
      <button type="button" class="btn-primary min-h-[36px] px-3 py-1 text-xs" onclick={onaction}>
        {actionLabel}
      </button>
      {#if onrefresh}
        <button
          type="button"
          class="text-xs font-semibold text-steel underline hover:text-brick"
          disabled={busy}
          onclick={onrefresh}
          title="Read the catalog again instead of using the saved answer"
        >
          Refresh
        </button>
      {/if}
    </div>
  {/if}
</div>
