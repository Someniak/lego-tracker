<script lang="ts">
  import { onMount } from "svelte";
  import { ApiError, api, requestWithTimeout } from "../lib/api";
  import { count, euro } from "../lib/format";
  import { flash, refresh, stats } from "../lib/stores";
  import {
    deltaTone,
    gainLine,
    needsRescan,
    refusedLine,
    rescanSummary,
    scanProgressPct,
    scanStatusLabel,
  } from "../lib/pricing";
  import type { PriceList, RescanReport, RescanStatus } from "../lib/types";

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
    up: "text-[#73bf69]",
    down: "text-[#f2495c]",
    flat: "text-[#8e9299]",
    none: "text-[#8e9299]",
  };

  function gainBadgeClass(gainCents: number): string {
    return GAIN_BADGE[deltaTone(gainCents)] ?? GAIN_BADGE.none;
  }

  let data = $state<PriceList | null>(null);
  let loadError = $state("");
  let loading = $state(true);

  /** True while the whole-collection scan runs. */
  let scanningAll = $state(false);
  /** Live progress from the server while the full scan runs. */
  let scanStatus = $state<RescanStatus | null>(null);
  let scanError = $state("");
  /** What the last full scan did, kept on the page so the counts can be read. */
  let report = $state<RescanReport | null>(null);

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

  const rescanTargets = $derived(data ? needsRescan(data.rows) : []);
  const scanPct = $derived(scanProgressPct(scanStatus));
  const scanLabel = $derived(scanStatusLabel(scanStatus));

  // A full scan is one catalog fetch per set, spaced out on the server, so the
  // shared 30 s timeout would cut it off mid-run. Two minutes covers ~300 sets.
  const RESCAN_TIMEOUT_MS = 120_000;
  let statusTimer: ReturnType<typeof setTimeout> | undefined;
  let pollGeneration = 0;

  async function pollStatus(generation: number) {
    if (generation !== pollGeneration) return;
    try {
      const next = await api.get<RescanStatus>("/pricing/refresh-status");
      if (generation === pollGeneration && next.running) scanStatus = next;
    } catch {
      // A transient poll failure must not hide the scan; keep the last state.
    }
    if (generation !== pollGeneration) return;
    statusTimer = setTimeout(() => void pollStatus(generation), 600);
  }

  async function rescanAll() {
    if (scanningAll) return;
    scanningAll = true;
    report = null;
    scanError = "";
    scanStatus = {
      running: true,
      total: 0,
      completed: 0,
      refreshed: 0,
      unpriced: 0,
      failed: 0,
      current_set: null,
    };
    const generation = ++pollGeneration;
    void pollStatus(generation);
    try {
      const fresh = await requestWithTimeout<RescanReport>(
        "/pricing/refresh",
        "POST",
        RESCAN_TIMEOUT_MS,
      );
      report = fresh;
      const clean = fresh.failed.length === 0 && fresh.refused.length === 0;
      flash(rescanSummary(fresh), clean ? "ok" : "err");
    } catch (err) {
      scanError = err instanceof ApiError ? err.message : "The price update failed.";
      flash(scanError, "err");
    } finally {
      pollGeneration += 1;
      if (statusTimer) {
        clearTimeout(statusTimer);
        statusTimer = undefined;
      }
      scanningAll = false;
      scanStatus = null;
      await Promise.all([load(), refresh()]);
    }
  }
</script>


<section class="border border-[#2c3235] bg-[#181b1f]" aria-labelledby="prices-title">
  <div class="flex flex-wrap items-center justify-between gap-2 border-b border-[#2c3235] px-3 py-2">
    <div class="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-0.5">
      <h2 id="prices-title" class="text-sm font-semibold text-[#d8d9da]">Current prices</h2>
      <p class="text-xs text-[#8e9299]">Sealed and opened worth today, against what you paid.</p>
    </div>

    <!-- The one control that spends requests for every set. -->
    {#if s && s.kits > 0}
      <button
        class="btn border-2 border-[#343a40] bg-[#22262b] px-3 text-[#d8d9da] hover:bg-[#2c3235]"
        disabled={scanningAll}
        onclick={rescanAll}
        title="Re-read the catalog for every set in the collection"
      >
        {#if scanningAll}
          <svg
            viewBox="0 0 24 24"
            class="h-4 w-4 animate-spin motion-reduce:animate-none"
            fill="none"
            stroke="currentColor"
            stroke-width="2.5"
            aria-hidden="true"
          >
            <circle cx="12" cy="12" r="9" stroke-opacity="0.25" />
            <path d="M21 12a9 9 0 0 0-9-9" stroke-linecap="round" />
          </svg>
        {:else}
          <svg viewBox="0 0 24 24" class="h-4 w-4" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
            <path d="M20 11a8 8 0 1 0-2.3 6.3" stroke-linecap="round" />
            <path d="M20 5v6h-6" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
        {/if}
        {scanningAll ? "Updating prices…" : "Update prices"}
      </button>
    {/if}
  </div>

  <div class="p-3">
    {#if scanningAll}
      <div
        class="mb-3 border-l-2 border-[#ff9830] bg-[#22262b] px-3 py-2"
        role="status"
        aria-live="polite"
      >
        <div class="flex items-start gap-2.5">
          <svg
            viewBox="0 0 24 24"
            class="mt-0.5 h-4 w-4 shrink-0 animate-spin text-[#ff9830] motion-reduce:animate-none"
            fill="none"
            stroke="currentColor"
            stroke-width="2.5"
            aria-hidden="true"
          >
            <circle cx="12" cy="12" r="9" stroke-opacity="0.25" />
            <path d="M21 12a9 9 0 0 0-9-9" stroke-linecap="round" />
          </svg>
          <div class="min-w-0 flex-1">
            <div class="flex flex-wrap items-baseline justify-between gap-2">
              <p class="text-xs font-semibold text-[#d8d9da]">Updating prices…</p>
              <p class="price text-xs text-[#d8d9da]">
                {#if scanStatus && scanStatus.total > 0}
                  {count(scanStatus.completed)} / {count(scanStatus.total)} sets
                {:else}
                  Preparing…
                {/if}
              </p>
            </div>
            <p class="mt-0.5 text-xs text-[#8e9299]">{scanLabel}</p>
            <div
              class="mt-1.5 h-1.5 overflow-hidden bg-[#2c3235]"
              role="progressbar"
              aria-label="Price update progress"
              aria-valuemin="0"
              aria-valuemax={scanStatus?.total || 0}
              aria-valuenow={scanPct === null ? undefined : scanStatus?.completed || 0}
            >
              {#if scanPct !== null}
                <div
                  class="h-full bg-[#ff9830] transition-[width] duration-300 motion-reduce:transition-none"
                  style="width: {scanPct}%"
                ></div>
              {:else}
                <div class="h-full w-1/3 animate-pulse bg-[#ff9830] motion-reduce:animate-none"></div>
              {/if}
            </div>
            {#if scanStatus && scanStatus.total > 0}
              <p class="mt-1 text-[0.7rem] text-[#8e9299]">
                Refreshed {count(scanStatus.refreshed)} · no price {count(scanStatus.unpriced)} · failed
                {count(scanStatus.failed)}
              </p>
            {/if}
          </div>
        </div>
      </div>
    {:else if scanError}
      <div class="mb-3 border-l-2 border-[#f2495c] bg-[#2a1f21] px-3 py-2" role="alert">
        <p class="text-xs font-semibold text-[#f2495c]">{scanError}</p>
        {#if s && s.kits > 0}
          <button
            class="mt-1.5 border border-[#343a40] bg-[#22262b] px-2.5 py-1 text-xs text-[#d8d9da] hover:bg-[#2c3235]"
            onclick={rescanAll}
          >
            Try again
          </button>
        {/if}
      </div>
    {:else if report}
      <div
        class="mb-3 flex items-start gap-2.5 border-l-2 px-3 py-2 {report.failed.length === 0 && report.refused.length === 0
          ? 'border-[#73bf69] bg-[#1f2a24]'
          : 'border-[#f2495c] bg-[#2a1f21]'}"
        role="status"
      >
        {#if report.failed.length === 0 && report.refused.length === 0}
          <svg viewBox="0 0 24 24" class="mt-0.5 h-4 w-4 shrink-0 text-[#73bf69]" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true">
            <circle cx="12" cy="12" r="9" />
            <path d="m8 12 2.5 2.5L16 9" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
        {:else}
          <svg viewBox="0 0 24 24" class="mt-0.5 h-4 w-4 shrink-0 text-[#f2495c]" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true">
            <path d="M12 4 3 20h18L12 4Z" stroke-linejoin="round" />
            <path d="M12 10v4M12 17h.01" stroke-linecap="round" />
          </svg>
        {/if}
        <div class="min-w-0 flex-1">
          <p
            class="text-xs font-semibold {report.failed.length === 0 && report.refused.length === 0
              ? 'text-[#73bf69]'
              : 'text-[#f2495c]'}"
          >
            {rescanSummary(report)}
          </p>
          {#if report.refused.length > 0}
            <p class="mt-1 text-xs text-[#a3a8b0]">
              {refusedLine(report.refused)} — those figures are averaged without {report.refused.length === 1 ? "it" : "them"}.
            </p>
          {/if}
          {#if report.failed.length > 0}
            <ul class="mt-1 space-y-0.5">
              {#each report.failed as failure (failure.set_number)}
                <li class="text-xs text-[#a3a8b0]">
                  <span class="price font-semibold text-[#d8d9da]">{failure.set_number}</span> — {failure.message}
                </li>
              {/each}
            </ul>
          {/if}
        </div>
      </div>
    {/if}

    {#if s}
      <div class="grid sm:grid-cols-2 sm:divide-x sm:divide-[#2c3235]">
        <div class="sm:pr-4">
          <div class="flex items-center gap-2">
            <span class="h-2 w-2 shrink-0 bg-[#73bf69]" aria-hidden="true"></span>
            <p class="text-xs font-medium text-[#a3a8b0]">Sealed today</p>
          </div>
          <p class="price mt-1.5 text-2xl leading-none font-semibold tabular-nums text-[#d8d9da]">
            {euro(sealedValue)}
          </p>
          <p class="mt-1 text-xs text-[#8e9299]">
            {#if sealedBoxes > 0}
              {count(sealedBoxes)} sealed set{sealedBoxes === 1 ? "" : "s"} owned
            {:else}
              No sealed sets owned
            {/if}
          </p>
          <div class="mt-2 flex flex-wrap items-baseline gap-x-3 gap-y-1 text-xs">
            {#if sealedBoxes === 0}
              <span class="text-[#8e9299]">Nothing to compare yet</span>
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
              <span class="text-[#8e9299]">Paid not recorded</span>
            {/if}
            <span class="text-[#8e9299]">
              Paid <span class="price text-[#d8d9da]">{sealedPaidKnown ? euro(sealedPaid) : "—"}</span>
            </span>
          </div>
        </div>

        <div class="mt-4 border-t border-[#2c3235] pt-4 sm:mt-0 sm:border-t-0 sm:pt-0 sm:pl-4">
          <div class="flex items-center gap-2">
            <span class="h-2 w-2 shrink-0 bg-[#5794f2]" aria-hidden="true"></span>
            <p class="text-xs font-medium text-[#a3a8b0]">Opened today</p>
          </div>
          <p class="price mt-1.5 text-2xl leading-none font-semibold tabular-nums text-[#d8d9da]">
            {euro(openedValue)}
          </p>
          <p class="mt-1 text-xs text-[#8e9299]">
            {#if openedBoxes > 0}
              {count(openedBoxes)} opened set{openedBoxes === 1 ? "" : "s"} owned
            {:else}
              No opened sets owned
            {/if}
          </p>
          <div class="mt-2 flex flex-wrap items-baseline gap-x-3 gap-y-1 text-xs">
            {#if openedBoxes === 0}
              <span class="text-[#8e9299]">Nothing to compare yet</span>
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
              <span class="text-[#8e9299]">Paid not recorded</span>
            {/if}
            <span class="text-[#8e9299]">
              Paid <span class="price text-[#d8d9da]">{openedPaidKnown ? euro(openedPaid) : "—"}</span>
            </span>
          </div>
        </div>
      </div>

      <div class="mt-4 flex flex-col gap-2 border-t border-[#2c3235] pt-2.5 text-xs text-[#8e9299] sm:flex-row sm:items-start sm:justify-between sm:gap-6">
        <p class="max-w-2xl">
          Valued from the latest market estimate, else retail. Paid is your recorded purchase price,
          else retail price. These totals match Collection worth and Spent on kits above.
        </p>
        <div class="shrink-0 sm:text-right">
          {#if loading && !data}
            <p>Checking which sets need a fresh quote…</p>
          {:else if loadError}
            <div class="flex flex-wrap items-center gap-2 sm:justify-end">
              <p class="font-semibold text-[#f2495c]" role="alert">{loadError}</p>
              <button class="border border-[#343a40] bg-[#22262b] px-2.5 py-1 text-xs text-[#d8d9da] hover:bg-[#2c3235]" onclick={load}>
                Try again
              </button>
            </div>
          {:else if rescanTargets.length > 0 && !scanningAll}
            <p class="text-[#a3a8b0]">
              <span class="font-semibold text-[#d8d9da]">
                {count(rescanTargets.length)}
                {rescanTargets.length === 1 ? "set needs" : "sets need"} a fresh quote
              </span>
              — <span class="font-semibold text-[#d8d9da]">Update prices</span> refreshes
              {rescanTargets.length === 1 ? "it" : "them"}.
            </p>
          {/if}
        </div>
      </div>
    {/if}
  </div>
</section>
