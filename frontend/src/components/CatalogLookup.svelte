<script lang="ts">
  import { ApiError, api, encodeSetNumber } from "../lib/api";
  import type { CatalogSet } from "../lib/types";
  import CatalogResultCard from "./CatalogResultCard.svelte";

  // The keyless catalog works without credentials, so the button is available
  // on a fresh install with nothing configured (see the parent form's status
  // gate for the provider availability check).
  //
  // Deliberately a single button rather than an automatic lookup on blur: even
  // though every answer is cached forever, the first lookup for a set spends a
  // request, and a collector typing "1030" on the way to "10305" should not
  // fire four of them.
  let {
    setNumber,
    disabled = false,
    prominent = false,
    onapply,
    onempty,
  }: {
    /** The set number currently typed in the form. */
    setNumber: string;
    disabled?: boolean;
    /** Main wizard action: use the filled primary style instead of the compact edit style. */
    prominent?: boolean;
    /** Hand the catalog result to the form. The form decides what to overwrite. */
    onapply: (result: CatalogSet) => void;
    /** The lookup found nothing (error/not in catalog): manual entry may unlock. */
    onempty?: () => void;
  } = $props();

  let busy = $state(false);
  let error = $state("");
  let result = $state<CatalogSet | null>(null);

  const canFetch = $derived(setNumber.trim().length > 0 && !disabled);

  export async function lookup(refresh = false) {
    if (busy || !canFetch) return;
    busy = true;
    error = "";
    result = null;
    try {
      const path = `/catalog/set/${encodeSetNumber(setNumber)}${refresh ? "/refresh" : ""}`;
      const found = refresh
        ? await api.post<CatalogSet>(path)
        : await api.get<CatalogSet>(path);
      // A 200 with no set facts is still "recovered nothing": let the form
      // unlock manual entry rather than prefilling blanks.
      if (!found.kit?.name?.trim()) {
        error = "The catalog has no details for that set.";
        onempty?.();
        return;
      }
      result = found;
    } catch (err) {
      error = err instanceof ApiError ? err.message : "The catalog lookup failed.";
      onempty?.();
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

<div class={prominent ? "contents" : "rounded-stud border-2 border-dashed border-plate bg-stud/60 p-3"}>
  <div class="flex flex-wrap items-center gap-2">
    <button
      type="button"
      class="{prominent
        ? 'btn-primary h-[44px] px-3 text-sm whitespace-nowrap'
        : 'btn-ghost min-h-[38px] px-3 py-1.5 text-xs'}
        disabled:opacity-50"
      disabled={busy || !canFetch}
      onclick={() => lookup()}
    >
      {#if busy}
        Looking up…
      {:else}
        {#if !prominent}
          <svg viewBox="0 0 24 24" class="h-4 w-4" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
            <circle cx="11" cy="11" r="7" />
            <path d="m16 16 4.5 4.5" stroke-linecap="round" />
          </svg>
        {/if}
        Fetch details
      {/if}
    </button>
  </div>

  {#if error}
    <div class="{prominent ? 'col-span-2' : 'mt-2'} flex items-start gap-2 rounded-stud border-2 border-brick/30 bg-brick/8 px-3 py-2">
      <p class="text-xs font-semibold text-brick" role="alert">{error}</p>
      <!-- A failure is not always final: a timeout is worth one retry, and the
           button below is cheaper than closing the form and losing the fields. -->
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
    <div class={prominent ? "col-span-2" : "mt-3"}>
      <CatalogResultCard
        {result}
        onaction={apply}
        onrefresh={() => lookup(true)}
        {busy}
      />
    </div>
  {/if}
</div>
