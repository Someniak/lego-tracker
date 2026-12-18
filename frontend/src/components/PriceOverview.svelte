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
  const combinedValue = $derived(s?.kits_value_cents ?? sealedValue + openedValue);
  const sealedPaid = $derived(sealed?.spent_cents ?? 0);
  const openedPaid = $derived(openedRows.reduce((sum, row) => sum + row.spent_cents, 0));
  const combinedPaid = $derived(s?.total_spent_cents ?? 0);
  const sealedPaidKnown = $derived(sealed?.spent_known ?? false);
  const openedPaidKnown = $derived(openedRows.some((row) => row.spent_known));
  const combinedPaidKnown = $derived(s?.total_spent_known ?? false);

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
  const combinedGain = $derived(paidGain(combinedValue, combinedPaid, combinedPaidKnown));
  const combinedGainPct = $derived(
    paidGainPct(combinedValue, combinedPaid, combinedPaidKnown),
  );

  const GAIN_BADGE: Record<string, string> = {
    up: "border-condSealed/30 bg-condSealed/10 text-condSealed",
    down: "border-brick/30 bg-brick/10 text-brick",
    flat: "border-plate bg-plate/40 text-steel",
    none: "border-plate bg-plate/30 text-steel",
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

<section class="mt-6" aria-labelledby="prices-title">
  <div class="flex flex-wrap items-end justify-between gap-3">
    <div>
      <p class="section-title text-brick">Collection value</p>
      <h2 id="prices-title" class="mt-0.5 text-2xl">Current prices</h2>
      <p class="mt-1 max-w-xl text-sm text-steel">
        How your live boxes are worth today — sealed and opened — against what you paid.
      </p>
    </div>

    <!-- The one control that spends requests for every set. -->
    {#if s && s.kits > 0}
      <button
        class="btn-primary shrink-0"
        disabled={scanningAll}
        onclick={rescanAll}
        title="Re-read the catalog for every set in the collection"
      >
        {#if scanningAll}
          <svg
            viewBox="0 0 24 24"
            class="h-5 w-5 animate-spin motion-reduce:animate-none"
            fill="none"
            stroke="currentColor"
            stroke-width="2.5"
            aria-hidden="true"
          >
            <circle cx="12" cy="12" r="9" stroke-opacity="0.25" />
            <path d="M21 12a9 9 0 0 0-9-9" stroke-linecap="round" />
          </svg>
        {:else}
          <svg viewBox="0 0 24 24" class="h-5 w-5" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
            <path d="M20 11a8 8 0 1 0-2.3 6.3" stroke-linecap="round" />
            <path d="M20 5v6h-6" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
        {/if}
        {scanningAll ? "Updating prices…" : "Update prices"}
      </button>
    {/if}
  </div>

  {#if scanningAll}
    <div
      class="mt-4 rounded-stud border-2 border-brick/30 bg-brick/5 p-4"
      role="status"
      aria-live="polite"
    >
      <div class="flex items-start gap-3">
        <svg
          viewBox="0 0 24 24"
          class="mt-0.5 h-5 w-5 shrink-0 animate-spin text-brick motion-reduce:animate-none"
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
            <p class="text-sm font-semibold text-night">Updating prices…</p>
            <p class="price text-xs font-semibold text-steel">
              {#if scanStatus && scanStatus.total > 0}
                {count(scanStatus.completed)} / {count(scanStatus.total)} sets
              {:else}
                Preparing…
              {/if}
            </p>
          </div>
          <p class="mt-0.5 text-xs text-steel">{scanLabel}</p>
          <div
            class="mt-2 h-2 overflow-hidden rounded-full bg-plate/70"
            role="progressbar"
            aria-label="Price update progress"
            aria-valuemin="0"
            aria-valuemax={scanStatus?.total || 0}
            aria-valuenow={scanPct === null ? undefined : scanStatus?.completed || 0}
          >
            {#if scanPct !== null}
              <div
                class="h-full bg-brick transition-[width] duration-300 motion-reduce:transition-none"
                style="width: {scanPct}%"
              ></div>
            {:else}
              <div class="h-full w-1/3 animate-pulse bg-brick motion-reduce:animate-none"></div>
            {/if}
          </div>
          {#if scanStatus && scanStatus.total > 0}
            <p class="mt-1.5 text-[0.65rem] text-steel">
              Refreshed {count(scanStatus.refreshed)} · no price {count(scanStatus.unpriced)} · failed
              {count(scanStatus.failed)}
            </p>
          {/if}
        </div>
      </div>
    </div>
  {:else if scanError}
    <div class="mt-4 rounded-stud border-2 border-brick/30 bg-brick/8 px-3 py-2" role="alert">
      <p class="text-sm font-semibold text-brick">{scanError}</p>
      {#if s && s.kits > 0}
        <button class="btn-ghost mt-2 min-h-[36px] px-3 py-1 text-xs" onclick={rescanAll}>
          Try again
        </button>
      {/if}
    </div>
  {:else if report}
    <div
      class="mt-4 flex items-start gap-3 rounded-stud border-2 px-3 py-2 {report.failed.length === 0 && report.refused.length === 0
        ? 'border-condSealed/35 bg-condSealed/8'
        : 'border-brick/30 bg-brick/8'}"
      role="status"
    >
      {#if report.failed.length === 0 && report.refused.length === 0}
        <svg viewBox="0 0 24 24" class="mt-0.5 h-5 w-5 shrink-0 text-condSealed" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true">
          <circle cx="12" cy="12" r="9" />
          <path d="m8 12 2.5 2.5L16 9" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      {:else}
        <svg viewBox="0 0 24 24" class="mt-0.5 h-5 w-5 shrink-0 text-brick" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true">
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
    <div class="mt-4 grid gap-3 sm:grid-cols-3">
      <div class="rounded-stud border-2 border-t-4 border-plate border-t-condSealed bg-white p-4 shadow-crisp-sm">
        <div class="flex items-start justify-between gap-2">
          <p class="section-title">Sealed today</p>
          <span
            class="flex h-8 w-8 shrink-0 items-center justify-center rounded-stud bg-condSealed/10 text-condSealed"
            aria-hidden="true"
          >
            <svg viewBox="0 0 24 24" class="h-4 w-4" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
              <path d="M21 8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16Z" />
              <path d="m3.3 7 8.7 5 8.7-5M12 22V12" />
            </svg>
          </span>
        </div>
        <p class="price mt-2 text-3xl leading-none font-bold tabular-nums text-night">
          {euro(sealedValue)}
        </p>
        <p class="mt-2 text-xs text-steel">
          {#if sealedBoxes > 0}
            {count(sealedBoxes)} sealed box{sealedBoxes === 1 ? "" : "es"} owned
          {:else}
            No sealed boxes owned
          {/if}
        </p>
        <div class="mt-3">
          {#if sealedBoxes === 0}
            <span class="text-xs text-steel">Nothing to compare yet</span>
          {:else if sealedGain !== null}
            <span
              class="inline-flex items-center gap-1 rounded-stud border px-2 py-0.5 text-xs font-semibold {gainBadgeClass(sealedGain)}"
            >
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
            <span class="text-xs text-steel">Paid not recorded</span>
          {/if}
        </div>
        <p class="mt-3 truncate border-t border-plate pt-2 text-[0.65rem] text-steel">
          Paid {sealedPaidKnown ? euro(sealedPaid) : "—"}
        </p>
      </div>

      <div class="rounded-stud border-2 border-t-4 border-plate border-t-condComplete bg-white p-4 shadow-crisp-sm">
        <div class="flex items-start justify-between gap-2">
          <p class="section-title">Opened today</p>
          <span
            class="flex h-8 w-8 shrink-0 items-center justify-center rounded-stud bg-condComplete/10 text-condComplete"
            aria-hidden="true"
          >
            <svg viewBox="0 0 24 24" class="h-4 w-4" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
              <path d="M3 9V7l9-4 9 4v2" />
              <path d="m3 9 9 4 9-4M3 9v10l9 4 9-4V9M12 13v10" />
            </svg>
          </span>
        </div>
        <p class="price mt-2 text-3xl leading-none font-bold tabular-nums text-night">
          {euro(openedValue)}
        </p>
        <p class="mt-2 text-xs text-steel">
          {#if openedBoxes > 0}
            {count(openedBoxes)} opened box{openedBoxes === 1 ? "" : "es"} owned
          {:else}
            No opened boxes owned
          {/if}
        </p>
        <div class="mt-3">
          {#if openedBoxes === 0}
            <span class="text-xs text-steel">Nothing to compare yet</span>
          {:else if openedGain !== null}
            <span
              class="inline-flex items-center gap-1 rounded-stud border px-2 py-0.5 text-xs font-semibold {gainBadgeClass(openedGain)}"
            >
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
            <span class="text-xs text-steel">Paid not recorded</span>
          {/if}
        </div>
        <p class="mt-3 truncate border-t border-plate pt-2 text-[0.65rem] text-steel">
          Paid {openedPaidKnown ? euro(openedPaid) : "—"}
        </p>
      </div>

      <div class="rounded-stud border-2 border-t-4 border-plate border-t-brick bg-stud/40 p-4 shadow-crisp-sm">
        <div class="flex items-start justify-between gap-2">
          <p class="section-title">Sealed + opened</p>
          <span
            class="flex h-8 w-8 shrink-0 items-center justify-center rounded-stud bg-brick/10 text-brick"
            aria-hidden="true"
          >
            <svg viewBox="0 0 24 24" class="h-4 w-4" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
              <path d="m12 2 9 5-9 5-9-5 9-5Z" />
              <path d="m3 12 9 5 9-5M3 17l9 5 9-5" />
            </svg>
          </span>
        </div>
        <p class="price mt-2 text-3xl leading-none font-bold tabular-nums text-night">
          {euro(combinedValue)}
        </p>
        <p class="mt-2 text-xs text-steel">
          {#if s.copies > 0}
            {count(s.copies)} live box{s.copies === 1 ? "" : "es"} owned
          {:else}
            No boxes owned yet
          {/if}
        </p>
        <div class="mt-3">
          {#if s.copies === 0}
            <span class="text-xs text-steel">Nothing to compare yet</span>
          {:else if combinedGain !== null}
            <span
              class="inline-flex items-center gap-1 rounded-stud border px-2 py-0.5 text-xs font-semibold {gainBadgeClass(combinedGain)}"
            >
              {#if deltaTone(combinedGain) === "up" || deltaTone(combinedGain) === "down"}
                <svg
                  viewBox="0 0 24 24"
                  class="h-3.5 w-3.5 {deltaTone(combinedGain) === "down" ? "rotate-180" : ""}"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="2.5"
                  aria-hidden="true"
                >
                  <path d="M12 19V5M5 12l7-7 7 7" stroke-linecap="round" stroke-linejoin="round" />
                </svg>
              {/if}
              {gainLine(combinedGain, combinedGainPct)}
            </span>
          {:else}
            <span class="text-xs text-steel">Paid not recorded</span>
          {/if}
        </div>
        <p class="price mt-3 truncate border-t border-plate pt-2 text-[0.65rem] text-steel">
          Sealed {euro(sealedValue)} + opened {euro(openedValue)} · Paid {combinedPaidKnown ? euro(combinedPaid) : "—"}
        </p>
      </div>
    </div>

    <div class="mt-3 rounded-stud border-2 border-plate bg-stud/60 p-4">
      <div class="flex items-start gap-3">
        <span
          class="flex h-9 w-9 shrink-0 items-center justify-center rounded-stud border border-plate bg-white text-brick"
          aria-hidden="true"
        >
          <svg viewBox="0 0 24 24" class="h-4 w-4" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
            <path d="M4 19V5M4 19h16" />
            <path d="m7 15 4-4 3 3 5-6" />
          </svg>
        </span>
        <div class="min-w-0">
          <p class="text-sm font-semibold text-night">Valued from your latest collected data</p>
          <p class="mt-0.5 text-xs text-steel">
            Each live box uses its latest market estimate, falling back to its retail price. Paid
            uses your recorded purchase price, falling back to RRP. These totals match Collection
            worth and Spent on kits above.
          </p>
        </div>
      </div>

      {#if loading && !data}
        <p class="mt-3 border-t border-plate pt-3 text-xs text-steel">
          Checking which sets need a fresh quote…
        </p>
      {:else if loadError}
        <div class="mt-3 flex flex-wrap items-center gap-2 border-t border-plate pt-3">
          <p class="text-xs font-semibold text-brick" role="alert">{loadError}</p>
          <button class="btn-ghost min-h-[36px] px-3 py-1 text-xs" onclick={load}>Try again</button>
        </div>
      {:else if rescanTargets.length > 0 && !scanningAll}
        <div class="mt-3 flex items-start gap-2 border-t border-plate pt-3 text-xs text-steel">
          <svg
            viewBox="0 0 24 24"
            class="mt-0.5 h-3.5 w-3.5 shrink-0 text-brick"
            fill="none"
            stroke="currentColor"
            stroke-width="2"
            aria-hidden="true"
          >
            <path d="M20 11a8 8 0 1 0-2.3 6.3" stroke-linecap="round" />
            <path d="M20 5v6h-6" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
          <p>
            <span class="font-semibold text-night">
              {count(rescanTargets.length)}
              {rescanTargets.length === 1 ? "set needs" : "sets need"} a fresh quote
            </span>
            — <span class="font-semibold text-night">Update prices</span> refreshes
            {rescanTargets.length === 1 ? "it" : "them"}.
          </p>
        </div>
      {/if}
    </div>
  {/if}
</section>
