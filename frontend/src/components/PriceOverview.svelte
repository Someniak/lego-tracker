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

  /** True while the whole-collection scan runs; bindable so the Actions menu can disable it. */
  let { scanningAll = $bindable(false) }: { scanningAll?: boolean } = $props();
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

  export async function rescanAll() {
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
      active_sets: [],
      sources: [],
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


<section class="border border-plate bg-white" aria-labelledby="prices-title">
  <div class="flex flex-wrap items-center justify-between gap-2 border-b border-plate px-3 py-2">
    <div class="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-0.5">
      <h2 id="prices-title" class="text-sm font-semibold text-night">Current prices</h2>
      <p class="text-xs text-steel">Sealed and opened worth today, against what you paid.</p>
    </div>
    {#if scanningAll}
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
    {#if scanningAll}
      <div
        class="mb-3 border-l-2 border-[#d97706] bg-[#fff7e8] px-3 py-2"
        role="status"
        aria-live="polite"
      >
        <div class="flex items-start gap-2.5">
          <svg
            viewBox="0 0 24 24"
            class="mt-0.5 h-4 w-4 shrink-0 animate-spin text-[#b45309] motion-reduce:animate-none"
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
              <p class="text-xs font-semibold text-night">Updating prices…</p>
              <p class="price text-xs text-night">
                {#if scanStatus && scanStatus.total > 0}
                  {count(scanStatus.completed)} / {count(scanStatus.total)} sets
                {:else}
                  Preparing…
                {/if}
              </p>
            </div>
            <p class="mt-0.5 text-xs text-steel">{scanLabel}</p>
            {#if scanStatus && scanStatus.active_sets.length > 0}
              <div class="mt-1 flex flex-wrap items-center gap-1.5 text-[0.7rem]" aria-label="Sets being queried">
                <span class="text-steel">Sets being queried:</span>
                {#each scanStatus.active_sets as set (set.set_number)}
                  <span
                    class="inline-flex min-w-0 max-w-full items-center gap-1 rounded-stud border border-plate bg-stud/50 px-1.5 py-0.5"
                    title={set.name}
                  >
                    <span class="font-mono font-semibold text-night">{set.set_number}</span>
                    <span class="truncate text-steel">{set.name}</span>
                  </span>
                {/each}
              </div>
            {/if}
            {#if scanStatus && scanStatus.sources.length > 0}
              <div class="mt-1 flex flex-wrap items-center gap-1.5 text-[0.7rem] text-steel" aria-label="APIs queried">
                <span>APIs queried:</span>
                {#each scanStatus.sources as source (source.id)}
                  <span
                    class="tag {source.active > 0
                      ? 'border-[#e0752d]/40 bg-[#fff7e8] text-[#9a4a00]'
                      : 'border-plate bg-stud/40 text-steel'}"
                    title={`${count(source.queried)} set lookups`}
                  >
                    {source.label}{#if source.active > 0}{" "}· {count(source.active)} active{/if}
                  </span>
                {/each}
              </div>
            {/if}
            <div
              class="mt-1.5 h-1.5 overflow-hidden bg-plate/60"
              role="progressbar"
              aria-label="Price update progress"
              aria-valuemin="0"
              aria-valuemax={scanStatus?.total || 0}
              aria-valuenow={scanPct === null ? undefined : scanStatus?.completed || 0}
            >
              {#if scanPct !== null}
                <div
                  class="h-full bg-[#e0752d] transition-[width] duration-300 motion-reduce:transition-none"
                  style="width: {scanPct}%"
                ></div>
              {:else}
                <div class="h-full w-1/3 animate-pulse bg-[#e0752d] motion-reduce:animate-none"></div>
              {/if}
            </div>
            {#if scanStatus && scanStatus.total > 0}
              <p class="mt-1 text-[0.7rem] text-steel">
                Refreshed {count(scanStatus.refreshed)} · no price {count(scanStatus.unpriced)} · failed
                {count(scanStatus.failed)}
              </p>
            {/if}
          </div>
        </div>
      </div>
    {:else if scanError}
      <div class="mb-3 border-l-2 border-brick bg-brick/5 px-3 py-2" role="alert">
        <p class="text-xs font-semibold text-brick">{scanError}</p>
        {#if s && s.kits > 0}
          <button
            class="btn-ghost mt-2 min-h-[36px] px-3 py-1 text-xs"
            onclick={rescanAll}
          >
            Try again
          </button>
        {/if}
      </div>
    {:else if report}
      <div
        class="mb-3 flex items-start gap-2.5 border-l-2 px-3 py-2 {report.failed.length === 0 && report.refused.length === 0
          ? 'border-condSealed bg-condSealed/5'
          : 'border-brick bg-brick/5'}"
        role="status"
      >
        {#if report.failed.length === 0 && report.refused.length === 0}
          <svg viewBox="0 0 24 24" class="mt-0.5 h-4 w-4 shrink-0 text-condSealed" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true">
            <circle cx="12" cy="12" r="9" />
            <path d="m8 12 2.5 2.5L16 9" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
        {:else}
          <svg viewBox="0 0 24 24" class="mt-0.5 h-4 w-4 shrink-0 text-brick" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true">
            <path d="M12 4 3 20h18L12 4Z" stroke-linejoin="round" />
            <path d="M12 10v4M12 17h.01" stroke-linecap="round" />
          </svg>
        {/if}
        <div class="min-w-0 flex-1">
          <p
            class="text-xs font-semibold {report.failed.length === 0 && report.refused.length === 0
              ? 'text-condSealed'
              : 'text-brick'}"
          >
            {rescanSummary(report)}
          </p>
          {#if report.refused.length > 0}
            <p class="mt-1 text-xs text-steel">
              {refusedLine(report.refused)} — those figures are averaged without {report.refused.length === 1 ? "it" : "them"}.
            </p>
          {/if}
          {#if report.failed.length > 0}
            <ul class="mt-1 space-y-0.5">
              {#each report.failed as failure (failure.set_number)}
                <li class="text-xs text-steel">
                  <span class="price font-semibold text-night">{failure.set_number}</span> — {failure.message}
                </li>
              {/each}
            </ul>
          {/if}
        </div>
      </div>
    {/if}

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
          {:else if rescanTargets.length > 0 && !scanningAll}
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
