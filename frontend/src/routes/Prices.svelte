<script lang="ts">
  import { onMount } from "svelte";
  import { ApiError, api, requestWithTimeout } from "../lib/api";
  import { count, euro, euroCompact, shortDate } from "../lib/format";
  import { flash } from "../lib/stores";
  import {
    DELTA_CLASSES,
    deltaTone,
    estimateCaption,
    filterPrices,
    gainLine,
    meanWorkings,
    needsRescan,
    oldestQuote,
    priceDelta,
    priceDeltaPct,
    refusedLine,
    rescanSummary,
    sortPrices,
    sourceList,
  } from "../lib/pricing";
  import { link } from "../lib/router";
  import type { PriceList, PriceRow, RescanReport, TotalSource } from "../lib/types";

  // The price tool: what every set in the collection would fetch today, sealed
  // and opened, against what LEGO asked for it at launch.
  //
  // Reading is free — GET /pricing answers from the permanent catalog cache, so
  // this screen opens instantly and works offline. Only the two rescan controls
  // spend a request, and both are explicit.
  let data = $state<PriceList | null>(null);
  let loadError = $state("");
  let loading = $state(true);

  let search = $state("");
  let sort = $state<"set" | "unopened" | "opened" | "gain">("set");
  /** Which set number is being rescanned, or "" for none. */
  let scanning = $state("");
  /** True while the whole-collection rescan runs. */
  let scanningAll = $state(false);
  /** What the last full rescan did, kept on screen so the counts can be read. */
  let report = $state<RescanReport | null>(null);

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

  onMount(load);

  const visible = $derived(data ? sortPrices(filterPrices(data.rows, search), sort) : []);
  const staleRows = $derived(data ? data.rows.filter((r) => r.is_stale) : []);
  const unpriced = $derived(data ? data.rows.filter((r) => !r.has_price) : []);
  const rescanTargets = $derived(data ? needsRescan(data.rows) : []);
  const lastQuote = $derived(data ? oldestQuote(data.rows) : null);
  const caption = $derived(data ? estimateCaption(data.totals) : null);

  /**
   * The sources behind a condition's total, as names.
   *
   * A mean is only honest if the screen says whose figures went into it, and
   * the two conditions are averaged independently, so this is per condition
   * rather than one line for the whole screen.
   */
  function sourceNames(sources: TotalSource[]): string {
    const names = sources.map((s) => s.label);
    if (names.length === 0) return "";
    if (names.length === 1) return names[0];
    return `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
  }

  // A full rescan is one catalog fetch per set, spaced out on the server, so the
  // shared 30 s timeout would cut it off mid-run. Two minutes covers ~300 sets.
  const RESCAN_TIMEOUT_MS = 120_000;

  async function rescanOne(row: PriceRow) {
    if (scanning || scanningAll) return;
    scanning = row.set_number;
    try {
      const updated = await api.post<PriceRow>(
        `/pricing/${encodeURIComponent(row.set_number)}/refresh`,
      );
      if (updated.refused_sources.length > 0) {
        flash(`Rescanned ${row.set_number} — ${refusedLine(updated.refused_sources)}.`, "err");
      } else {
        flash(`Rescanned ${row.set_number}.`);
      }
      await load();
    } catch (err) {
      flash(err instanceof ApiError ? err.message : "That rescan failed.", "err");
    } finally {
      scanning = "";
    }
  }

  async function rescanAll() {
    if (scanning || scanningAll) return;
    scanningAll = true;
    report = null;
    try {
      report = await requestWithTimeout<RescanReport>("/pricing/refresh", "POST", RESCAN_TIMEOUT_MS);
      // The report names what failed or refused; the toast only states the shape
      // of the run so the row-level detail below is where a collector looks.
      const clean = report.failed.length === 0 && report.refused.length === 0;
      flash(rescanSummary(report), clean ? "ok" : "err");
      await load();
    } catch (err) {
      flash(err instanceof ApiError ? err.message : "The rescan failed.", "err");
    } finally {
      scanningAll = false;
    }
  }

  function deltaLabel(row: PriceRow): string {
    const delta = priceDelta(row.intro_cents, row.unopened_cents);
    if (delta === null) return "—";
    const pct = priceDeltaPct(row.intro_cents, row.unopened_cents);
    const sign = delta > 0 ? "+" : delta < 0 ? "−" : "";
    const amount = euro(Math.abs(delta));
    return pct === null ? `${sign}${amount}` : `${sign}${amount} (${pct > 0 ? "+" : ""}${pct}%)`;
  }
</script>

<div class="flex flex-wrap items-start justify-between gap-3">
  <div>
    <h1 class="text-3xl text-brick">Prices</h1>
    <p class="mt-0.5 text-sm text-steel">
      What each set would fetch today: sealed and opened, against LEGO's introduction price.
    </p>
  </div>

  <!-- The one control that spends requests. Disabled while a scan runs so a
       double tap cannot start two runs over the same collection. -->
  {#if data && data.rows.length > 0}
    <button
      class="btn-primary shrink-0"
      disabled={scanningAll || scanning !== ""}
      onclick={rescanAll}
      title="Re-read the catalog for every set in the collection"
    >
      <svg viewBox="0 0 24 24" class="h-5 w-5" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
        <path d="M20 11a8 8 0 1 0-2.3 6.3" stroke-linecap="round" />
        <path d="M20 5v6h-6" stroke-linecap="round" stroke-linejoin="round" />
      </svg>
      {scanningAll ? "Rescanning…" : "Rescan all"}
    </button>
  {/if}
</div>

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
        Add a kit and this page fills in what it would sell for — no account, no API key.
      </p>
      <a href="/" use:link class="btn-primary mt-4">Go to the collection</a>
    </div>
  {:else}
    <!-- The estimate, and the caveat that makes it honest. Two condition cards,
         each carrying its total, its signal and its percentage, then the
         combined figure: what the whole collection is worth sold both ways. -->
    <div class="mt-5 grid gap-3 sm:grid-cols-3">
      <div class="relative overflow-hidden rounded-stud border-2 border-brick bg-brick p-5 text-white shadow-crisp">
        <p class="text-xs font-semibold tracking-[0.14em] text-white/75 uppercase">Sealed today</p>
        <p class="mt-1 text-3xl leading-none font-bold tabular-nums">
          {euro(data.totals.unopened_cents)}
        </p>
        <p class="mt-2 text-xs text-white/85">
          {count(data.totals.sealed_boxes_priced)} of {count(data.totals.sealed_boxes)} sealed box{data.totals.sealed_boxes === 1 ? "" : "es"} priced
        </p>
        <p class="price mt-1 text-sm font-semibold text-white">
          {#if data.totals.compared_sets > 0}
            {gainLine(data.totals.unopened_gain_cents, data.totals.unopened_gain_pct)}
          {:else}
            Nothing to compare yet
          {/if}
        </p>
        {#if sourceNames(data.totals.sealed_sources)}
          <p class="mt-1 truncate text-[0.65rem] text-white/70">
            mean of {sourceNames(data.totals.sealed_sources)}
          </p>
        {/if}
      </div>

      <div class="relative overflow-hidden rounded-stud border-2 border-plate bg-white p-5 shadow-crisp">
        <p class="text-xs font-semibold tracking-[0.14em] text-steel uppercase">Opened today</p>
        <p class="mt-1 text-3xl leading-none font-bold tabular-nums text-night">
          {euro(data.totals.opened_cents)}
        </p>
        <p class="mt-2 text-xs text-steel">
          {count(data.totals.opened_boxes_priced)} of {count(data.totals.opened_boxes)} opened box{data.totals.opened_boxes === 1 ? "" : "es"} priced
        </p>
        <p class="price mt-1 text-sm font-semibold {DELTA_CLASSES[deltaTone(data.totals.opened_gain_cents)]}">
          {#if data.totals.compared_sets > 0}
            {gainLine(data.totals.opened_gain_cents, data.totals.opened_gain_pct)}
          {:else}
            Nothing to compare yet
          {/if}
        </p>
        {#if sourceNames(data.totals.opened_sources)}
          <p class="mt-1 truncate text-[0.65rem] text-steel">
            mean of {sourceNames(data.totals.opened_sources)}
          </p>
        {/if}
      </div>

      <div class="relative overflow-hidden rounded-stud border-2 border-plate bg-white p-5 shadow-crisp">
        <p class="text-xs font-semibold tracking-[0.14em] text-steel uppercase">Sealed + opened</p>
        <p class="mt-1 text-3xl leading-none font-bold tabular-nums text-night">
          {euro(data.totals.combined_cents)}
        </p>
        <p class="mt-2 text-xs text-steel">
          Both ways · {euro(data.totals.combined_intro_cents)} at introduction
        </p>
        <p class="price mt-1 text-sm font-semibold {DELTA_CLASSES[deltaTone(data.totals.combined_gain_cents)]}">
          {#if data.totals.compared_sets > 0}
            {gainLine(data.totals.combined_gain_cents, data.totals.combined_gain_pct)}
          {:else}
            Nothing to compare yet
          {/if}
        </p>
      </div>
    </div>

    <p class="mt-2 text-xs text-steel">
      {#if caption}{caption.text}{/if}
      {#if lastQuote}· oldest quote {shortDate(lastQuote)}{/if}
      · figures are the mean of every source that has one
    </p>

    <!-- Where the numbers come from. Every source is asked, so this lists what
         each one actually contributed instead of implying a single origin. -->
    {#if data.sources.length > 0}
      <details class="mt-2 rounded-stud border border-plate bg-white px-3 py-2">
        <summary class="cursor-pointer text-xs font-semibold text-steel select-none">
          Price sources — all asked, no account or API key
        </summary>
        <ol class="mt-2 space-y-1">
          {#each data.sources as source, index (source.id)}
            <li class="flex flex-wrap items-baseline gap-x-2 text-xs">
              <span class="price w-4 text-steel">{index + 1}.</span>
              <span class="font-semibold {source.priced_sets > 0 ? 'text-night' : 'text-steel'}">{source.label}</span>
              {#if source.primary && source.priced_sets > 0}
                <span class="rounded-stud bg-brick/10 px-1.5 py-0.5 text-[0.6rem] font-semibold tracking-wide text-brick uppercase">
                  most sets
                </span>
              {/if}
              <span class="text-steel">
                {#if source.priced_sets > 0}
                  priced {count(source.priced_sets)} set{source.priced_sets === 1 ? "" : "s"}
                {:else}
                  no figures on this table yet
                {/if}
              </span>
            </li>
          {/each}
        </ol>
        <p class="mt-2 text-xs text-steel">
          Each row names the source it came from. A source that cannot answer is skipped, never
          guessed at — and a set with no figure keeps the last quote it had.
        </p>
      </details>
    {/if}

    {#if report}
      <div
        class="mt-3 rounded-stud border-2 px-3 py-2 {report.failed.length === 0 && report.refused.length === 0
          ? 'border-condSealed/35 bg-condSealed/8'
          : 'border-brick/30 bg-brick/8'}"
        role="status"
      >
        <p
          class="text-xs font-semibold {report.failed.length === 0 && report.refused.length === 0
            ? 'text-condSealed'
            : 'text-brick'}"
        >
          {rescanSummary(report)}
        </p>
        {#if report.refused.length > 0}
          <!--
            A refusal is named, not counted away: it silently thins the mean, so
            the average on screen covers fewer figures than the source list
            suggests. This is the only place that discrepancy is visible.
          -->
          <p class="mt-1 text-xs text-steel">
            {refusedLine(report.refused)} — those figures are averaged without {report.refused.length === 1 ? "it" : "them"}.
          </p>
        {/if}
        {#if report.failed.length > 0}
          <!-- Listed rather than counted away: a retry wants the numbers. -->
          <ul class="mt-1 space-y-0.5">
            {#each report.failed as failure (failure.set_number)}
              <li class="text-xs text-steel">
                <span class="price font-semibold text-night">{failure.set_number}</span> — {failure.message}
              </li>
            {/each}
          </ul>
        {/if}
      </div>
    {/if}

    <!-- Which sets are worth a request, stated before the button is pressed. -->
    {#if rescanTargets.length > 0 && !scanningAll}
      <p class="mt-2 text-xs text-steel">
        {count(rescanTargets.length)} set{rescanTargets.length === 1 ? "" : "s"} without a current price —
        <span class="font-semibold text-night">Rescan all</span> fetches {rescanTargets.length === 1 ? "it" : "them"}.
      </p>
    {/if}

    <!-- Filters. Client-side, over the whole table, so typing is instant. -->
    <div class="mt-4 flex flex-wrap items-center gap-2">
      <div class="relative min-w-[12rem] flex-1">
        <label class="sr-only" for="price-search">Search sets</label>
        <input
          id="price-search"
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

      <label class="sr-only" for="price-sort">Sort by</label>
      <select id="price-sort" class="field w-auto" bind:value={sort}>
        <option value="set">Set number</option>
        <option value="unopened">Sealed value</option>
        <option value="opened">Opened value</option>
        <option value="gain">Change since launch</option>
      </select>
    </div>

    {#if staleRows.length > 0 || unpriced.length > 0}
      <div class="mt-3 flex flex-wrap items-center gap-x-4 gap-y-1 rounded-stud border border-plate bg-white px-3 py-2 text-xs text-steel">
        {#if unpriced.length > 0}
          <span>
            <span class="font-semibold text-night">{count(unpriced.length)}</span>
            never looked up
          </span>
        {/if}
        {#if staleRows.length > 0}
          <span>
            <span class="font-semibold text-night">{count(staleRows.length)}</span>
            older than {data.stale_after_days} days
          </span>
        {/if}
        <span class="ml-auto">Stale prices are still shown — they are the last quote, not a guess.</span>
      </div>
    {/if}

    {#if visible.length === 0}
      <div class="card mt-5 text-center">
        <p class="text-sm text-steel">No set matches that search.</p>
        <button class="btn-ghost mt-3" onclick={() => (search = "")}>Clear search</button>
      </div>
    {:else}
      <!-- A table on wide screens; the same data as stacked cards on a phone,
           because six money columns do not survive 375px. -->
      <div class="mt-4 hidden overflow-x-auto rounded-stud border-2 border-plate bg-white shadow-crisp md:block">
        <table class="w-full border-collapse text-sm">
          <thead>
            <tr class="border-b-2 border-plate text-left text-[0.65rem] font-semibold tracking-[0.1em] text-steel uppercase">
              <th scope="col" class="px-3 py-2">Set</th>
              <th scope="col" class="px-3 py-2 text-right">Boxes</th>
              <th scope="col" class="px-3 py-2 text-right">Introduction</th>
              <th scope="col" class="px-3 py-2 text-right">Sealed</th>
              <th scope="col" class="px-3 py-2 text-right">Opened</th>
              <th scope="col" class="px-3 py-2 text-right">Change</th>
              <th scope="col" class="px-3 py-2"><span class="sr-only">Actions</span></th>
            </tr>
          </thead>
          <tbody>
            {#each visible as row (row.kit_id)}
              {@const delta = priceDelta(row.intro_cents, row.unopened_cents)}
              {@const tone = deltaTone(delta)}
              <tr class="border-b border-plate/70 last:border-0 hover:bg-stud/60">
                <td class="px-3 py-2">
                  <a href="/kit/{row.kit_id}" use:link class="group block min-w-0">
                    <span class="price text-xs font-bold text-brick">{row.set_number}</span>
                    <span class="block max-w-[22rem] truncate font-semibold text-night group-hover:text-brick" title={row.name}>
                      {row.name}
                    </span>
                    <span class="block truncate text-xs text-steel">{row.theme || "No theme"}</span>
                  </a>
                </td>
                <td class="price px-3 py-2 text-right text-night">{count(row.owned_count)}</td>
                <td class="px-3 py-2 text-right">
                  {#if row.intro_cents !== null}
                    <span class="price text-night">{euro(row.intro_cents)}</span>
                    {#if row.intro_is_estimate}
                      <!-- The catalog's "RRP" for a retired set it never sold is
                           an aftermarket figure, not a shelf price. -->
                      <span class="ml-1 align-middle text-xs text-steel" title="Aftermarket estimate, not a shelf price">est.</span>
                    {:else if row.intro_source === "recorded"}
                      <span class="ml-1 align-middle text-xs text-steel" title="The retail price you recorded">rec.</span>
                    {/if}
                  {:else}
                    <span class="text-steel">—</span>
                  {/if}
                </td>
                <td class="px-3 py-2 text-right">
                  {#if row.unopened_cents !== null}
                    <span class="price font-semibold text-night">{euro(row.unopened_cents)}</span>
                    <!-- The provenance is per condition: sealed and opened are
                         averaged independently, and over different sources. -->
                    {#if sourceList(row.sealed_sources)}
                      <span
                        class="block text-[0.65rem] text-steel"
                        title={meanWorkings(row.sealed_sources) || sourceList(row.sealed_sources)}
                      >
                        {row.sealed_sources.length > 1 ? "mean of " : ""}{sourceList(row.sealed_sources)}
                      </span>
                    {/if}
                  {:else}
                    <span class="text-xs text-steel">no price</span>
                  {/if}
                </td>
                <td class="px-3 py-2 text-right">
                  {#if row.opened_cents !== null}
                    <span class="price text-night">{euro(row.opened_cents)}</span>
                    {#if sourceList(row.opened_sources)}
                      <span
                        class="block text-[0.65rem] text-steel"
                        title={meanWorkings(row.opened_sources) || sourceList(row.opened_sources)}
                      >
                        {row.opened_sources.length > 1 ? "mean of " : ""}{sourceList(row.opened_sources)}
                      </span>
                    {/if}
                  {:else}
                    <span class="text-xs text-steel">—</span>
                  {/if}
                </td>
                <td class="px-3 py-2 text-right">
                  <span class="price text-xs font-semibold {DELTA_CLASSES[tone]}">{deltaLabel(row)}</span>
                </td>
                <td class="px-2 py-2 text-right whitespace-nowrap">
                  <button
                    class="rounded-stud px-2 py-1 text-xs font-semibold text-steel transition hover:bg-plate/40 hover:text-brick disabled:opacity-40"
                    disabled={scanning !== "" || scanningAll}
                    onclick={() => rescanOne(row)}
                    title="Read this set's price from the catalog again"
                  >
                    {scanning === row.set_number ? "…" : "Rescan"}
                  </button>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>

      <!-- Phone layout: one card per set, the same numbers. -->
      <ul class="mt-4 space-y-2 md:hidden">
        {#each visible as row (row.kit_id)}
          {@const delta = priceDelta(row.intro_cents, row.unopened_cents)}
          <li class="rounded-stud border-2 border-plate bg-white p-3 shadow-crisp-sm">
            <div class="flex items-start justify-between gap-2">
              <a href="/kit/{row.kit_id}" use:link class="min-w-0">
                <p class="price text-xs font-bold text-brick">{row.set_number}</p>
                <p class="truncate text-sm font-semibold text-night">{row.name}</p>
                <p class="truncate text-xs text-steel">{row.theme || "No theme"} · {count(row.owned_count)} box{row.owned_count === 1 ? "" : "es"}</p>
              </a>
              <button
                class="shrink-0 rounded-stud px-2 py-1 text-xs font-semibold text-steel hover:text-brick disabled:opacity-40"
                disabled={scanning !== "" || scanningAll}
                onclick={() => rescanOne(row)}
              >
                {scanning === row.set_number ? "…" : "Rescan"}
              </button>
            </div>
            <dl class="mt-2 grid grid-cols-3 gap-2 border-t border-plate pt-2">
              <div>
                <dt class="text-[0.6rem] font-semibold tracking-wide text-steel uppercase">Intro</dt>
                <dd class="price text-sm text-night">
                  {row.intro_cents !== null ? euroCompact(row.intro_cents) : "—"}
                </dd>
              </div>
              <div>
                <dt class="text-[0.6rem] font-semibold tracking-wide text-steel uppercase">Sealed</dt>
                <dd class="price text-sm font-semibold text-night">
                  {row.unopened_cents !== null ? euroCompact(row.unopened_cents) : "—"}
                </dd>
              </div>
              <div>
                <dt class="text-[0.6rem] font-semibold tracking-wide text-steel uppercase">Opened</dt>
                <dd class="price text-sm text-night">
                  {row.opened_cents !== null ? euroCompact(row.opened_cents) : "—"}
                </dd>
              </div>
            </dl>
            <p class="mt-1 text-xs {DELTA_CLASSES[deltaTone(delta)]}">
              {delta === null ? "No comparison yet" : `${delta > 0 ? "Up" : delta < 0 ? "Down" : "Level"} ${euro(Math.abs(delta))} since launch`}
            </p>
            {#if sourceList(row.sealed_sources)}
              <p class="mt-0.5 text-[0.65rem] text-steel">
                sealed {row.sealed_sources.length > 1 ? "mean" : "price"} from {sourceList(
                  row.sealed_sources,
                )}
              </p>
            {/if}
          </li>
        {/each}
      </ul>

      <p class="mt-4 text-center text-xs text-steel">
        Showing {count(visible.length)} of {count(data.rows.length)} sets ·
        market figures are a snapshot from public sources, kept in this database.
      </p>
    {/if}
  {/if}
{/if}
