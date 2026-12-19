<script lang="ts">
  import { ApiError, api, encodeSetNumber } from "../lib/api";
  import { euro } from "../lib/format";
  import type { CatalogSet } from "../lib/types";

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

  // The image comes from our own origin: the backend stores the bytes, so this
  // is one request to us and never a hotlink to a CDN.
  const imageSrc = $derived(
    result ? `/api/catalog/image/set/${encodeSetNumber(result.kit.set_number)}` : "",
  );

  export async function lookup(refresh = false) {
    if (busy || !canFetch) return;
    busy = true;
    error = "";
    result = null;
    try {
      const query = refresh ? "?refresh=true" : "";
      const found = await api.get<CatalogSet>(
        `/catalog/set/${encodeSetNumber(setNumber)}${query}`,
      );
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

  const foundLabel = $derived(
    result?.retail_is_estimate
      ? "The catalog's price for this set is an aftermarket estimate."
      : "",
  );
</script>

<div class={prominent ? "" : "rounded-stud border-2 border-dashed border-plate bg-stud/60 p-3"}>
  <div class="flex flex-wrap items-center gap-2">
    <button
      type="button"
      class="{prominent
        ? 'btn-primary w-full min-h-[44px] px-4 text-sm'
        : 'btn-ghost min-h-[38px] px-3 py-1.5 text-xs'}
        disabled:opacity-50"
      disabled={busy || !canFetch}
      onclick={() => lookup()}
    >
      {#if busy}
        Looking up…
      {:else}
        <svg viewBox="0 0 24 24" class="h-4 w-4" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
          <circle cx="11" cy="11" r="7" />
          <path d="m16 16 4.5 4.5" stroke-linecap="round" />
        </svg>
        Fetch details
      {/if}
    </button>
  </div>

  {#if error}
    <div class="mt-2 flex items-start gap-2 rounded-stud border-2 border-brick/30 bg-brick/8 px-3 py-2">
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
    <div class="mt-3 rounded-stud border-2 border-condSealed/35 bg-white p-2.5">
      <div class="flex items-start gap-2.5">
        <!-- The picture is still the fastest recognition cue, just a compact thumb. -->
        <img
          src={imageSrc}
          alt={result.kit.name}
          class="h-16 w-16 shrink-0 rounded-stud border border-plate bg-stud/40 object-contain"
          loading="lazy"
        />
        <div class="min-w-0 flex-1">
          <div class="flex flex-wrap items-baseline gap-x-1.5">
            <p class="text-sm leading-snug font-semibold text-night">
              {result.kit.set_number} · {result.kit.name}
            </p>
            <span class="text-[0.65rem] font-semibold tracking-wide text-condSealed uppercase">
              Found
              {#if result.from_cache}
                <!-- Say so plainly: it explains why it was instant, and that no
                     request was spent. -->
                <span class="font-normal normal-case text-steel">(saved)</span>
              {/if}
            </span>
          </div>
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

      <div class="mt-2 flex flex-wrap items-center gap-2">
        <button type="button" class="btn-primary min-h-[36px] px-3 py-1 text-xs" onclick={apply}>
          Use these details
        </button>
        <button
          type="button"
          class="text-xs font-semibold text-steel underline hover:text-brick"
          disabled={busy}
          onclick={() => lookup(true)}
          title="Read the catalog again instead of using the saved answer"
        >
          Refresh
        </button>
      </div>
    </div>
  {/if}
</div>
