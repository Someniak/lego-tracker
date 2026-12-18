<script lang="ts">
  import { scale, fade } from "svelte/transition";
  import { ApiError, api, requestWithTimeout } from "../lib/api";
  import { count, euro, shortDate } from "../lib/format";
  import { flash, refresh } from "../lib/stores";
  import {
    deltaTone,
    estimateCaption,
    gainLine,
    needsRescan,
    oldestQuote,
    refusedLine,
    rescanSummary,
    scanProgressPct,
    scanStatusLabel,
  } from "../lib/pricing";
  import { link } from "../lib/router";
  import type {
    PriceList,
    RescanReport,
    RescanStatus,
    TotalSource,
  } from "../lib/types";

  // The collection's price tool, shown as a popup from the Collection action
  // menu. Opening reads GET /api/pricing (free, offline-capable). Only the
  // explicit update controls spend requests: one set, or the whole collection.
  let {
    open = false,
    autostart = false,
    onclose,
  }: {
    open?: boolean;
    /** True when opened via the "Update prices" action. */
    autostart?: boolean;
    onclose: () => void;
  } = $props();

  let data = $state<PriceList | null>(null);
  let loadError = $state("");
  let loading = $state(true);

  /** True while the whole-collection scan runs. */
  let scanningAll = $state(false);
  /** Live progress from the server while the full scan runs. */
  let scanStatus = $state<RescanStatus | null>(null);
  let scanError = $state("");
  /** What the last full scan did, kept in the popup so the counts can be read. */
  let report = $state<RescanReport | null>(null);

  const reducedMotion =
    typeof window !== "undefined" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const panelIn = { duration: reducedMotion ? 0 : 140, start: 0.96, opacity: 0 };
  const backdrop = { duration: reducedMotion ? 0 : 110 };

  async function load() {
    loading = true;
    loadError = "";
    try {
      data = await api.get<PriceList>("/pricing");
    } catch (err) {
      loadError = err instanceof ApiError ? err.message : "Could not load prices.";
    } finally {
      loading = false;
    }
  }

  let wasOpen = false;
  $effect(() => {
    if (open && !wasOpen) {
      wasOpen = true;
      void onOpen();
    }
    if (!open) wasOpen = false;
  });

  async function onOpen() {
    report = null;
    scanError = "";
    scanStatus = null;
    scanningAll = false;
    data = null;
    await load();
    if (autostart) void rescanAll();
  }

  const rescanTargets = $derived(data ? needsRescan(data.rows) : []);
  const lastQuote = $derived(data ? oldestQuote(data.rows) : null);
  const caption = $derived(data ? estimateCaption(data.totals) : null);
  const missingQuotes = $derived(
    data ? Math.max(0, data.totals.sets - data.totals.sets_priced) : 0,
  );
  const coveragePct = $derived(
    data && data.totals.sets > 0
      ? Math.min(100, Math.max(0, Math.round((data.totals.sets_priced / data.totals.sets) * 100)))
      : 0,
  );
  const scanPct = $derived(scanProgressPct(scanStatus));
  const scanLabel = $derived(scanStatusLabel(scanStatus));

  const GAIN_BADGE: Record<string, string> = {
    up: "border-condSealed/30 bg-condSealed/10 text-condSealed",
    down: "border-brick/30 bg-brick/10 text-brick",
    flat: "border-plate bg-plate/40 text-steel",
    none: "border-plate bg-plate/30 text-steel",
  };

  function gainBadgeClass(gainCents: number): string {
    return GAIN_BADGE[deltaTone(gainCents)] ?? GAIN_BADGE.none;
  }

  /**
   * The sources behind a condition's total, as names.
   *
   * A mean is only honest if the popup says whose figures went into it, and the
   * two conditions are averaged independently, so this is per condition.
   */
  function sourceNames(sources: TotalSource[]): string {
    const names = sources.map((s) => s.label);
    if (names.length === 0) return "";
    if (names.length === 1) return names[0];
    return `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
  }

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

  function close() {
    if (scanningAll) return;
    onclose();
  }

  function onKey(event: KeyboardEvent) {
    if (open && event.key === "Escape") close();
  }
</script>

<svelte:window onkeydown={onKey} />

{#if open}
  <div class="fixed inset-0 z-[60] overflow-y-auto">
    <!-- A real button as the backdrop, so closing outside is keyboard-reachable.
         Disabled mid-scan so the live status cannot disappear before the report. -->
    <button
      type="button"
      class="fixed inset-0 cursor-default bg-night/40"
      aria-label="Close current prices"
      onclick={close}
      disabled={scanningAll}
      transition:fade={backdrop}
    ></button>
    <div class="relative flex min-h-full items-start justify-center p-4 sm:items-center">
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="prices-title"
        class="relative my-auto w-full max-w-4xl rounded-stud border-2 border-plate bg-white p-5 shadow-crisp sm:p-6"
        in:scale={panelIn}
        out:fade={backdrop}
      >
        <div class="flex flex-wrap items-start justify-between gap-3">
          <div>
            <p class="section-title text-brick">Collection value</p>
            <h2 id="prices-title" class="mt-0.5 text-2xl">Current prices</h2>
            <p class="mt-1 max-w-xl text-sm text-steel">
              What your boxes would fetch today — sealed, opened, and both ways — against LEGO's
              introduction price.
            </p>
          </div>

          <div class="flex items-center gap-2">
            <!-- The one control that spends requests for every set. -->
            {#if data && data.rows.length > 0}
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
            <button
              type="button"
              class="icon-btn"
              aria-label="Close current prices"
              title={scanningAll ? "Wait for the price update to finish" : "Close"}
              disabled={scanningAll}
              onclick={close}
            >
              <svg viewBox="0 0 24 24" class="h-5 w-5" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true">
                <path d="m6 6 12 12M18 6 6 18" stroke-linecap="round" />
              </svg>
            </button>
          </div>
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
            {#if data && data.rows.length > 0}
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

{#if loading && !data}
  <p class="py-10 text-center text-sm text-steel">Loading prices…</p>
{:else if loadError}
  <div class="card mt-5">
    <p class="text-sm font-semibold text-brick" role="alert">{loadError}</p>
    <button class="btn-ghost mt-3" onclick={load}>Try again</button>
  </div>
{:else if data}
  {#if data.rows.length === 0}
    <div class="card mt-5 text-center">
      <h2 class="text-lg">Nothing to price yet</h2>
      <p class="mx-auto mt-1 max-w-md text-sm text-steel">
        Add a kit and its current prices will appear here — no account, no API key.
      </p>
      <a href="/" use:link class="btn-primary mt-4">Go to the collection</a>
    </div>
  {:else}
    <!-- Three equally weighted condition cards: the value, how many boxes it
         covers, its move since introduction, and where the mean came from. -->
    <div class="mt-5 grid gap-3 sm:grid-cols-3">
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
          {euro(data.totals.unopened_cents)}
        </p>
        <p class="mt-2 text-xs text-steel">
          {count(data.totals.sealed_boxes_priced)} of {count(data.totals.sealed_boxes)} sealed
          box{data.totals.sealed_boxes === 1 ? "" : "es"} priced
        </p>
        <div class="mt-3">
          {#if data.totals.compared_sets > 0}
            <span
              class="inline-flex items-center gap-1 rounded-stud border px-2 py-0.5 text-xs font-semibold {gainBadgeClass(
                data.totals.unopened_gain_cents,
              )}"
            >
              {#if deltaTone(data.totals.unopened_gain_cents) === "up" || deltaTone(data.totals.unopened_gain_cents) === "down"}
                <svg
                  viewBox="0 0 24 24"
                  class="h-3.5 w-3.5 {deltaTone(data.totals.unopened_gain_cents) === "down" ? "rotate-180" : ""}"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="2.5"
                  aria-hidden="true"
                >
                  <path d="M12 19V5M5 12l7-7 7 7" stroke-linecap="round" stroke-linejoin="round" />
                </svg>
              {/if}
              {gainLine(data.totals.unopened_gain_cents, data.totals.unopened_gain_pct)}
            </span>
          {:else}
            <span class="text-xs text-steel">Nothing to compare yet</span>
          {/if}
        </div>
        {#if sourceNames(data.totals.sealed_sources)}
          <p class="mt-3 truncate border-t border-plate pt-2 text-[0.65rem] text-steel">
            Mean of {sourceNames(data.totals.sealed_sources)}
          </p>
        {/if}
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
          {euro(data.totals.opened_cents)}
        </p>
        <p class="mt-2 text-xs text-steel">
          {count(data.totals.opened_boxes_priced)} of {count(data.totals.opened_boxes)} opened
          box{data.totals.opened_boxes === 1 ? "" : "es"} priced
        </p>
        <div class="mt-3">
          {#if data.totals.compared_sets > 0}
            <span
              class="inline-flex items-center gap-1 rounded-stud border px-2 py-0.5 text-xs font-semibold {gainBadgeClass(
                data.totals.opened_gain_cents,
              )}"
            >
              {#if deltaTone(data.totals.opened_gain_cents) === "up" || deltaTone(data.totals.opened_gain_cents) === "down"}
                <svg
                  viewBox="0 0 24 24"
                  class="h-3.5 w-3.5 {deltaTone(data.totals.opened_gain_cents) === "down" ? "rotate-180" : ""}"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="2.5"
                  aria-hidden="true"
                >
                  <path d="M12 19V5M5 12l7-7 7 7" stroke-linecap="round" stroke-linejoin="round" />
                </svg>
              {/if}
              {gainLine(data.totals.opened_gain_cents, data.totals.opened_gain_pct)}
            </span>
          {:else}
            <span class="text-xs text-steel">Nothing to compare yet</span>
          {/if}
        </div>
        {#if sourceNames(data.totals.opened_sources)}
          <p class="mt-3 truncate border-t border-plate pt-2 text-[0.65rem] text-steel">
            Mean of {sourceNames(data.totals.opened_sources)}
          </p>
        {/if}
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
          {euro(data.totals.combined_cents)}
        </p>
        <p class="mt-2 text-xs text-steel">
          {euro(data.totals.combined_intro_cents)} at introduction
        </p>
        <div class="mt-3">
          {#if data.totals.compared_sets > 0}
            <span
              class="inline-flex items-center gap-1 rounded-stud border px-2 py-0.5 text-xs font-semibold {gainBadgeClass(
                data.totals.combined_gain_cents,
              )}"
            >
              {#if deltaTone(data.totals.combined_gain_cents) === "up" || deltaTone(data.totals.combined_gain_cents) === "down"}
                <svg
                  viewBox="0 0 24 24"
                  class="h-3.5 w-3.5 {deltaTone(data.totals.combined_gain_cents) === "down" ? "rotate-180" : ""}"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="2.5"
                  aria-hidden="true"
                >
                  <path d="M12 19V5M5 12l7-7 7 7" stroke-linecap="round" stroke-linejoin="round" />
                </svg>
              {/if}
              {gainLine(data.totals.combined_gain_cents, data.totals.combined_gain_pct)}
            </span>
          {:else}
            <span class="text-xs text-steel">Nothing to compare yet</span>
          {/if}
        </div>
        <p class="price mt-3 truncate border-t border-plate pt-2 text-[0.65rem] text-steel">
          Sealed {euro(data.totals.unopened_cents)} + opened {euro(data.totals.opened_cents)}
        </p>
      </div>
    </div>

    <!-- Data coverage, freshness and the next useful action in one scannable
         panel instead of a run-on footnote. -->
    <div class="mt-3 rounded-stud border-2 border-plate bg-stud/60 p-4">
      <div class="flex flex-wrap items-start justify-between gap-4">
        <div class="flex min-w-0 items-start gap-3">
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
            <p class="text-sm font-semibold text-night">
              {count(data.totals.sets_priced)} of {count(data.totals.sets)} set{data.totals.sets === 1 ? "" : "s"} priced
            </p>
            <p class="mt-0.5 text-xs text-steel">
              {#if data.totals.sets === 0 || data.totals.copies === 0}
                {caption?.text}
              {:else if caption?.partial}
                {count(missingQuotes)} without a current quote
                {missingQuotes === 1 ? "is" : "are"} not counted in the totals
              {:else}
                Every listed set has a current quote
              {/if}
              {#if lastQuote}· Oldest quote {shortDate(lastQuote)}{/if}
              · Figures average every source with a quote
            </p>
          </div>
        </div>
        {#if data.totals.sets > 0}
          <div class="flex shrink-0 items-center gap-2">
            <div
              class="h-2 w-28 overflow-hidden rounded-full bg-plate/70"
              role="progressbar"
              aria-label="Sets with a current price"
              aria-valuemin="0"
              aria-valuemax={data.totals.sets}
              aria-valuenow={data.totals.sets_priced}
            >
              <div
                class="h-full bg-brick transition-[width] duration-300 motion-reduce:transition-none"
                style="width: {coveragePct}%"
              ></div>
            </div>
            <span class="price text-xs font-semibold text-steel">{coveragePct}%</span>
          </div>
        {/if}
      </div>

      {#if rescanTargets.length > 0 && !scanningAll}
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
{/if}
      </div>
    </div>
  </div>
{/if}
