<script lang="ts">
  import { onMount } from "svelte";
  import { ApiError, api } from "../lib/api";
  import { count, euro } from "../lib/format";
  import { stats } from "../lib/stores";
  import { deltaTone, gainLine, needsRescan } from "../lib/pricing";
  import { priceScan } from "../lib/priceScan";
  import type { PriceList } from "../lib/types";
  import PriceScanStatus from "./PriceScanStatus.svelte";

  // The Dashboard's price tiles. The values themselves come from the same
  // collection-worth totals as the rest of the Dashboard (latest market
  // snapshot, retail fallback) so the numbers always reconcile. GET /api/pricing
  // is read only to know which sets still need a fresh quote; the explicit
  // Update prices action spends requests.
  const s = $derived($stats);
  const sealed = $derived(s?.by_condition?.find((row) => row.condition === "sealed") ?? null);
  const openedRows = $derived(
    s?.by_condition?.filter((row) => row.condition !== "sealed") ?? [],
  );
  const sealedBoxes = $derived(sealed?.copies ?? 0);
  const openedBoxes = $derived(openedRows.reduce((sum, row) => sum + row.copies, 0));
  const sealedValue = $derived(sealed?.value_cents ?? 0);
  const openedValue = $derived(openedRows.reduce((sum, row) => sum + row.value_cents, 0));
  const sealedPaid = $derived(sealed?.spent_cents ?? 0);
  const openedPaid = $derived(openedRows.reduce((sum, row) => sum + row.spent_cents, 0));
  const sealedPaidKnown = $derived(sealed?.spent_known ?? false);
  const openedPaidKnown = $derived(openedRows.some((row) => row.spent_known));

  function paidGain(value: number, paid: number, known: boolean): number | null {
    return known ? value - paid : null;
  }

  function paidGainPct(value: number, paid: number, known: boolean): number | null {
    if (!known || paid <= 0) return null;
    return Math.round(((value - paid) / paid) * 100);
  }

  const sealedGain = $derived(paidGain(sealedValue, sealedPaid, sealedPaidKnown));
  const sealedGainPct = $derived(paidGainPct(sealedValue, sealedPaid, sealedPaidKnown));
  const openedGain = $derived(paidGain(openedValue, openedPaid, openedPaidKnown));
  const openedGainPct = $derived(paidGainPct(openedValue, openedPaid, openedPaidKnown));

  const GAIN_BADGE: Record<string, string> = {
    up: "text-condSealed",
    down: "text-brick",
    flat: "text-steel",
    none: "text-steel",
  };

  function gainBadgeClass(gainCents: number): string {
    return GAIN_BADGE[deltaTone(gainCents)] ?? GAIN_BADGE.none;
  }

  let data = $state<PriceList | null>(null);
  let loadError = $state("");
  let loading = $state(true);

  async function load() {
    loading = true;
    loadError = "";
    try {
      data = await api.get<PriceList>("/pricing");
    } catch (err) {
      loadError = err instanceof ApiError ? err.message : "Could not load price update status.";
    } finally {
      loading = false;
    }
  }

  onMount(load);

  // A scan can be started from Collection while this panel is mounted (or
  // navigated back to mid-scan). Reload the fresh-quote notice when it ends.
  let wasScanning = false;
  $effect(() => {
    const scanning = $priceScan.scanning;
    if (wasScanning && !scanning) void load();
    wasScanning = scanning;
  });

  const rescanTargets = $derived(data ? needsRescan(data.rows) : []);
</script>


<section class="border border-plate bg-white" aria-labelledby="prices-title">
  <div class="flex flex-wrap items-center justify-between gap-2 border-b border-plate px-3 py-2">
    <div class="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-0.5">
      <h2 id="prices-title" class="text-sm font-semibold text-night">Current prices</h2>
      <p class="text-xs text-steel">Sealed and opened worth today, against what you paid.</p>
    </div>
    {#if $priceScan.scanning}
      <span class="flex items-center gap-1.5 text-xs font-medium text-[#b45309]">
        <svg
          viewBox="0 0 24 24"
          class="h-3.5 w-3.5 animate-spin motion-reduce:animate-none"
          fill="none"
          stroke="currentColor"
          stroke-width="2.5"
          aria-hidden="true"
        >
          <circle cx="12" cy="12" r="9" stroke-opacity="0.25" />
          <path d="M21 12a9 9 0 0 0-9-9" stroke-linecap="round" />
        </svg>
        Updating prices…
      </span>
    {/if}
  </div>

  <div class="p-3">
    <PriceScanStatus />

    {#if s}
      <div class="grid sm:grid-cols-2 sm:divide-x sm:divide-plate">
        <div class="sm:pr-4">
          <div class="flex items-center gap-2">
            <span class="h-2 w-2 shrink-0 bg-condSealed" aria-hidden="true"></span>
            <p class="text-xs font-medium text-steel">Sealed today</p>
          </div>
          <p class="price mt-1.5 text-2xl leading-none font-semibold tabular-nums text-night">
            {euro(sealedValue)}
          </p>
          <p class="mt-1 text-xs text-steel">
            {#if sealedBoxes > 0}
              {count(sealedBoxes)} sealed set{sealedBoxes === 1 ? "" : "s"} owned
            {:else}
              No sealed sets owned
            {/if}
          </p>
          <div class="mt-2 flex flex-wrap items-baseline gap-x-3 gap-y-1 text-xs">
            {#if sealedBoxes === 0}
              <span class="text-steel">Nothing to compare yet</span>
            {:else if sealedGain !== null}
              <span class="inline-flex items-center gap-1 font-semibold {gainBadgeClass(sealedGain)}">
                {#if deltaTone(sealedGain) === "up" || deltaTone(sealedGain) === "down"}
                  <svg
                    viewBox="0 0 24 24"
                    class="h-3.5 w-3.5 {deltaTone(sealedGain) === "down" ? "rotate-180" : ""}"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="2.5"
                    aria-hidden="true"
                  >
                    <path d="M12 19V5M5 12l7-7 7 7" stroke-linecap="round" stroke-linejoin="round" />
                  </svg>
                {/if}
                {gainLine(sealedGain, sealedGainPct)}
              </span>
            {:else}
              <span class="text-steel">Paid not recorded</span>
            {/if}
            <span class="text-steel">
              Paid <span class="price text-night">{sealedPaidKnown ? euro(sealedPaid) : "—"}</span>
            </span>
          </div>
        </div>

        <div class="mt-4 border-t border-plate pt-4 sm:mt-0 sm:border-t-0 sm:pt-0 sm:pl-4">
          <div class="flex items-center gap-2">
            <span class="h-2 w-2 shrink-0 bg-condComplete" aria-hidden="true"></span>
            <p class="text-xs font-medium text-steel">Opened today</p>
          </div>
          <p class="price mt-1.5 text-2xl leading-none font-semibold tabular-nums text-night">
            {euro(openedValue)}
          </p>
          <p class="mt-1 text-xs text-steel">
            {#if openedBoxes > 0}
              {count(openedBoxes)} opened set{openedBoxes === 1 ? "" : "s"} owned
            {:else}
              No opened sets owned
            {/if}
          </p>
          <div class="mt-2 flex flex-wrap items-baseline gap-x-3 gap-y-1 text-xs">
            {#if openedBoxes === 0}
              <span class="text-steel">Nothing to compare yet</span>
            {:else if openedGain !== null}
              <span class="inline-flex items-center gap-1 font-semibold {gainBadgeClass(openedGain)}">
                {#if deltaTone(openedGain) === "up" || deltaTone(openedGain) === "down"}
                  <svg
                    viewBox="0 0 24 24"
                    class="h-3.5 w-3.5 {deltaTone(openedGain) === "down" ? "rotate-180" : ""}"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="2.5"
                    aria-hidden="true"
                  >
                    <path d="M12 19V5M5 12l7-7 7 7" stroke-linecap="round" stroke-linejoin="round" />
                  </svg>
                {/if}
                {gainLine(openedGain, openedGainPct)}
              </span>
            {:else}
              <span class="text-steel">Paid not recorded</span>
            {/if}
            <span class="text-steel">
              Paid <span class="price text-night">{openedPaidKnown ? euro(openedPaid) : "—"}</span>
            </span>
          </div>
        </div>
      </div>

      <div class="mt-4 flex flex-col gap-2 border-t border-plate pt-2.5 text-xs text-steel sm:flex-row sm:items-start sm:justify-between sm:gap-6">
        <p class="max-w-2xl">
          Valued from the latest market estimate, else retail. Paid is your recorded purchase price,
          else retail price. These totals match Collection worth and Spent on kits above.
        </p>
        <div class="shrink-0 sm:text-right">
          {#if loading && !data}
            <p>Checking which sets need a fresh quote…</p>
          {:else if loadError}
            <div class="flex flex-wrap items-center gap-2 sm:justify-end">
              <p class="font-semibold text-brick" role="alert">{loadError}</p>
              <button class="btn-ghost min-h-[36px] px-3 py-1 text-xs" onclick={load}>
                Try again
              </button>
            </div>
          {:else if rescanTargets.length > 0 && !$priceScan.scanning}
            <p class="text-steel">
              <span class="font-semibold text-night">
                {count(rescanTargets.length)}
                {rescanTargets.length === 1 ? "set needs" : "sets need"} a fresh quote
              </span>
              — <span class="font-semibold text-night">Update prices</span> refreshes
              {rescanTargets.length === 1 ? "it" : "them"}.
            </p>
          {/if}
        </div>
      </div>
    {/if}
  </div>
</section>
