<script lang="ts">
  import { onMount } from "svelte";
  import { ApiError, api, requestWithTimeout } from "../lib/api";
  import { flash, refresh, loading } from "../lib/stores";
  import { centsToInput, count, euro, parseEuroToCents, shortDate, shortDateTime } from "../lib/format";
  import { conditionClasses, conditionLabel, copyValueCaption, gain } from "../lib/collection";
  import { labelFor, typicalPrices } from "../lib/pricing";
  import { link, navigate } from "../lib/router";
  import type { Copy, Kit, KitPriceHistory, PriceHistoryPoint } from "../lib/types";
  import ConfirmModal from "../components/ConfirmModal.svelte";
  import CopyFormModal from "../components/CopyFormModal.svelte";
  import KitFormModal from "../components/KitFormModal.svelte";
  import PriceHistoryChart from "../components/PriceHistoryChart.svelte";
  import SetThumb from "../components/SetThumb.svelte";

  let { id }: { id: number } = $props();

  // The kit itself comes from the shared store (already loaded by the collection
  // screen); the copies are per-kit and fetched here.
  const HISTORY_PAGE_SIZE = 5;
  let kit = $state<Kit | null>(null);
  let copies = $state<Copy[]>([]);
  let priceHistory = $state<PriceHistoryPoint[]>([]);
  let historyPage = $state(1);
  let loadError = $state("");
  let priceBusy = $state(false);
  let detailsBusy = $state(false);
  let actionsOpen = $state(false);
  let actionsWrap = $state<HTMLDivElement>();
  let actionsButton = $state<HTMLButtonElement>();

  let showKitForm = $state(false);
  let copyForm = $state<{ open: boolean; copy: Copy | null }>({ open: false, copy: null });

  let pending = $state<{
    title: string;
    subtitle: string;
    message: string;
    confirmLabel: string;
    danger: boolean;
    run: () => Promise<void>;
  } | null>(null);
  let busy = $state(false);

  let selling = $state<Copy | null>(null);
  let salePrice = $state("");

  async function load() {
    loading.set(true);
    loadError = "";
    try {
      // Refresh the shared lists too: arriving here from a deep link means they
      // may not have been loaded yet, and the copy screen shows kit context.
      const [kitOut, copyOut, priceOut] = await Promise.all([
        api.get<Kit>(`/kits/${id}`),
        api.get<Copy[]>(`/kits/${id}/copies`),
        api.get<KitPriceHistory>(`/kits/${id}/prices`),
      ]);
      kit = kitOut;
      copies = copyOut;
      priceHistory = priceOut.history;
      historyPage = 1;
    } catch (err) {
      loadError = err instanceof ApiError ? err.message : "Could not load that kit.";
    } finally {
      loading.set(false);
    }
  }

  function closeActions(restoreFocus = false) {
    actionsOpen = false;
    if (restoreFocus) actionsButton?.focus();
  }

  function onWindowClick(event: MouseEvent) {
    if (actionsOpen && actionsWrap && !actionsWrap.contains(event.target as Node)) {
      actionsOpen = false;
    }
  }

  function onWindowKey(event: KeyboardEvent) {
    if (actionsOpen && event.key === "Escape") {
      event.preventDefault();
      closeActions(true);
    }
  }

  async function refreshPrice() {
    if (!kit || priceBusy || detailsBusy) return;
    priceBusy = true;
    try {
      await api.post(`/pricing/${encodeURIComponent(kit.set_number)}/refresh`);
      await Promise.all([load(), refresh()]);
      flash("Prices refreshed.");
    } catch (err) {
      flash(err instanceof ApiError ? err.message : "Could not refresh that set's prices.", "err");
    } finally {
      priceBusy = false;
    }
  }

  function startRefreshPrices() {
    if (priceBusy || detailsBusy) return;
    actionsOpen = false;
    void refreshPrice();
  }

  async function refreshSetDetails() {
    if (!kit || detailsBusy || priceBusy) return;
    detailsBusy = true;
    try {
      const result = await requestWithTimeout<{ changed: boolean; kit: Kit }>(
        `/kits/${id}/refresh-details`,
        "POST",
        120_000,
      );
      await Promise.all([load(), refresh()]);
      flash(result.changed ? "Set details refreshed." : "Set details are already up to date.");
    } catch (err) {
      flash(err instanceof ApiError ? err.message : "Could not refresh that set's details.", "err");
    } finally {
      detailsBusy = false;
    }
  }

  function startRefreshDetails() {
    if (detailsBusy || priceBusy) return;
    actionsOpen = false;
    void refreshSetDetails();
  }

  onMount(load);

  const liveCopies = $derived(copies.filter((c) => !c.is_sold));
  const soldCopies = $derived(copies.filter((c) => c.is_sold));
  const ownedCount = $derived(liveCopies.reduce((sum, c) => sum + c.quantity, 0));
  const ownedPieces = $derived(ownedCount * (kit?.piece_count ?? 0));
  const liveValue = $derived.by(() => {
    const known = liveCopies
      .map((c) => c.total_value_cents)
      .filter((v): v is number => v !== null);
    return known.length > 0 ? known.reduce((sum, v) => sum + v, 0) : null;
  });
  const spent = $derived(
    liveCopies.reduce((sum, c) => sum + c.quantity * (c.effective_paid_cents ?? 0), 0),
  );
  const paidKnown = $derived(liveCopies.some((c) => c.effective_paid_cents !== null));
  const gainValue = $derived(liveValue === null || !paidKnown ? null : gain(liveValue, spent));
  const soldTotal = $derived(soldCopies.reduce((sum, c) => sum + c.quantity * (c.sold_price_cents ?? 0), 0));
  const historyPageCount = $derived(
    Math.max(1, Math.ceil(priceHistory.length / HISTORY_PAGE_SIZE)),
  );
  const currentHistoryPage = $derived(
    Math.min(Math.max(1, historyPage), historyPageCount),
  );
  const visibleHistory = $derived(
    priceHistory.slice(
      (currentHistoryPage - 1) * HISTORY_PAGE_SIZE,
      currentHistoryPage * HISTORY_PAGE_SIZE,
    ),
  );
  const typical = $derived(typicalPrices(priceHistory));
  const typicalNew = $derived(
    priceHistory.length === 0 ? (kit?.market_new_cents ?? null) : typical.new.cents,
  );
  const typicalUsed = $derived(
    priceHistory.length === 0 ? (kit?.market_used_cents ?? null) : typical.used.cents,
  );
  const typicalAsOf = $derived(typical.latestAt ?? kit?.market_fetched_at ?? null);

  async function runPending() {
    if (!pending) return;
    busy = true;
    try {
      await pending.run();
    } catch (err) {
      flash(err instanceof ApiError ? err.message : "Something went wrong.", "err");
    } finally {
      busy = false;
      pending = null;
    }
  }

  function askDeleteCopy(copy: Copy) {
    // Capture the id: `copies` is replaced by the reload, and closing over the
    // object would be closing over a row that no longer exists.
    const copyId = copy.id;
    pending = {
      title: "Remove this copy?",
      subtitle: `${copy.quantity} × ${kit?.set_number}`,
      message: "It leaves your collection's totals. Nothing else is affected.",
      confirmLabel: "Remove",
      danger: true,
      run: async () => {
        await api.del(`/copies/${copyId}`);
        await Promise.all([load(), refresh()]);
        flash("Copy removed.");
      },
    };
  }

  function askDeleteKit() {
    if (!kit) return;
    const kitId = kit.id;
    const label = `${kit.set_number} ${kit.name}`;
    pending = {
      title: "Delete this kit?",
      subtitle: label,
      message: "The set and every copy of it leave your collection and its totals.",
      confirmLabel: "Delete kit",
      danger: true,
      run: async () => {
        await api.del(`/kits/${kitId}`);
        await refresh();
        flash(`Deleted ${label}.`);
        navigate("/");
      },
    };
  }

  function askUnsell(copy: Copy) {
    const copyId = copy.id;
    pending = {
      title: "Put this copy back?",
      subtitle: `${copy.quantity} × ${kit?.set_number}`,
      message: "It returns to your live collection and counts towards the totals again.",
      confirmLabel: "Put back",
      danger: false,
      run: async () => {
        await api.post(`/copies/${copyId}/unsell`);
        await Promise.all([load(), refresh()]);
        flash("Copy is back in the collection.");
      },
    };
  }

  function openSell(copy: Copy) {
    selling = copy;
    // Pre-fill with what it is worth now: an unedited sale should be an easy
    // accept, not a blank field.
    salePrice =
      copy.effective_value_cents === null ? "" : centsToInput(copy.effective_value_cents);
  }

  async function confirmSell() {
    if (!selling) return;
    const cents = parseEuroToCents(salePrice);
    if (cents === null) {
      flash("That sale price is not a valid amount.", "err");
      return;
    }
    const copyId = selling.id;
    busy = true;
    try {
      await api.post(`/copies/${copyId}/sell`, { sold_price_cents: cents });
      selling = null;
      await Promise.all([load(), refresh()]);
      flash(`Marked as sold for ${euro(cents)}.`);
    } catch (err) {
      flash(err instanceof ApiError ? err.message : "Could not mark that copy sold.", "err");
    } finally {
      busy = false;
    }
  }
</script>

<svelte:window onclick={onWindowClick} onkeydown={onWindowKey} />

{#if $loading && !kit}
  <p class="py-10 text-center text-sm text-steel">Loading…</p>
{:else if loadError || !kit}
  <div class="card mt-5 text-center">
    <p class="text-sm font-semibold text-brick">{loadError || "That kit is not in your collection."}</p>
    <a href="/" use:link class="btn-ghost mt-3">Back to the collection</a>
  </div>
{:else}
  <a href="/" use:link class="inline-flex items-center gap-1.5 text-sm font-semibold text-steel hover:text-brick">
    <svg viewBox="0 0 24 24" class="h-4 w-4" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true">
      <path d="M15 5l-7 7 7 7" stroke-linecap="round" stroke-linejoin="round" />
    </svg>
    Collection
  </a>

  <div class="mt-2 flex flex-wrap items-start justify-between gap-3">
    <div class="flex min-w-0 items-start gap-3">
      <!-- The box, at the size it is recognised by. -->
      <SetThumb setNumber={kit.set_number} name={kit.name} size="thumb" />
      <div class="min-w-0">
        <p class="font-mono text-sm font-bold text-brick">{kit.set_number}</p>
        <h1 class="text-3xl leading-tight text-night">{kit.name}</h1>
        <p class="mt-1 text-sm text-steel">
          {kit.theme || "No theme"}{kit.release_year ? ` · ${kit.release_year}` : ""} ·
          {count(kit.piece_count)} pieces{kit.minifig_count > 0
            ? ` · ${count(kit.minifig_count)} minifigs`
            : ""}
        </p>
      </div>
    </div>
    <div class="flex flex-wrap items-center gap-2">
      <div class="relative" bind:this={actionsWrap}>
        <button
          type="button"
          bind:this={actionsButton}
          class="btn-ghost"
          aria-haspopup="menu"
          aria-expanded={actionsOpen}
          disabled={priceBusy || detailsBusy}
          onclick={() => (actionsOpen = !actionsOpen)}
        >
          Actions
          <svg
            viewBox="0 0 24 24"
            class="h-3.5 w-3.5 transition-transform {actionsOpen ? 'rotate-180' : ''}"
            fill="none"
            stroke="currentColor"
            stroke-width="2.5"
            aria-hidden="true"
          >
            <path d="m6 9 6 6 6-6" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
        </button>

        {#if actionsOpen}
          <div
            class="absolute right-0 z-30 mt-2 w-56 rounded-stud border-2 border-plate bg-white p-1.5 shadow-crisp"
            role="menu"
            aria-label="Set actions"
          >
            <button
              type="button"
              role="menuitem"
              class="flex w-full items-center gap-2.5 rounded-stud px-2.5 py-2 text-left text-sm font-medium text-night transition hover:bg-stud/70 disabled:pointer-events-none disabled:opacity-50"
              disabled={priceBusy || detailsBusy}
              onclick={startRefreshPrices}
            >
              <svg
                viewBox="0 0 24 24"
                class="h-4 w-4 shrink-0 text-steel {priceBusy
                  ? 'animate-spin motion-reduce:animate-none'
                  : ''}"
                fill="none"
                stroke="currentColor"
                stroke-width="2"
                aria-hidden="true"
              >
                <path d="M20 11a8 8 0 1 0-2.3 6.3" stroke-linecap="round" />
                <path d="M20 5v6h-6" stroke-linecap="round" stroke-linejoin="round" />
              </svg>
              {priceBusy ? "Refreshing prices…" : "Refresh prices"}
            </button>
            <button
              type="button"
              role="menuitem"
              class="flex w-full items-center gap-2.5 rounded-stud px-2.5 py-2 text-left text-sm font-medium text-night transition hover:bg-stud/70 disabled:pointer-events-none disabled:opacity-50"
              disabled={priceBusy || detailsBusy}
              onclick={startRefreshDetails}
            >
              <svg
                viewBox="0 0 24 24"
                class="h-4 w-4 shrink-0 text-steel {detailsBusy
                  ? 'animate-spin motion-reduce:animate-none'
                  : ''}"
                fill="none"
                stroke="currentColor"
                stroke-width="2"
                aria-hidden="true"
              >
                <path
                  d="M4 5.5A2.5 2.5 0 0 1 6.5 3H20v16H6.5A2.5 2.5 0 0 0 4 21V5.5Z"
                  stroke-linejoin="round"
                />
                <path d="M4 18.5A2.5 2.5 0 0 1 6.5 16H20" stroke-linejoin="round" />
              </svg>
              {detailsBusy ? "Refreshing details…" : "Refresh set details"}
            </button>
          </div>
        {/if}
      </div>
      <button class="btn-ghost" onclick={() => (showKitForm = true)}>Edit kit</button>
      <button class="btn-ghost text-brick" onclick={askDeleteKit}>Delete</button>
    </div>
  </div>

  {#if kit.notes}
    <p class="mt-3 rounded-stud border-l-4 border-plate bg-white px-3 py-2 text-sm text-night/80">{kit.notes}</p>
  {/if}

  <!-- What this set contributes to the collection, stated before the copies so
       the individual rows have context. -->
  <dl class="mt-4 grid grid-cols-2 gap-2 sm:grid-cols-3 lg:grid-cols-5">
    <div class="rounded-stud border-2 border-plate bg-white p-3">
      <dt class="text-[0.65rem] font-semibold tracking-wide text-steel uppercase">You own</dt>
      <dd class="price text-lg font-bold text-night">{count(ownedCount)}</dd>
    </div>
    <div class="rounded-stud border-2 border-plate bg-white p-3">
      <dt class="text-[0.65rem] font-semibold tracking-wide text-steel uppercase">Pieces</dt>
      <dd class="price text-lg font-bold text-night">{count(ownedPieces)}</dd>
    </div>
    <div class="rounded-stud border-2 border-plate bg-white p-3">
      <dt class="text-[0.65rem] font-semibold tracking-wide text-steel uppercase">Total value</dt>
      <dd class="price text-lg font-bold text-night">
        {liveValue === null ? "—" : euro(liveValue)}
      </dd>
      {#if ownedCount > 0 && gainValue !== null}
        <!-- The comparison is the reason someone records a purchase price. -->
        <dd class="text-xs font-semibold {gainValue >= 0 ? 'text-condSealed' : 'text-brick'}">
          {gainValue >= 0 ? "+" : ""}{euro(gainValue)}
        </dd>
      {/if}
    </div>
    <div class="rounded-stud border-2 border-plate bg-white p-3">
      <dt class="text-[0.65rem] font-semibold tracking-wide text-steel uppercase">Paid</dt>
      <dd class="price text-lg font-bold text-night">{paidKnown ? euro(spent) : "—"}</dd>
    </div>
    <div class="rounded-stud border-2 border-plate bg-white p-3">
      <dt class="text-[0.65rem] font-semibold tracking-wide text-steel uppercase">Retail price</dt>
      <dd class="price text-lg font-bold text-night">
        {kit.retail_price_cents > 0 ? euro(kit.retail_price_cents) : "—"}
      </dd>
    </div>
  </dl>

  {#snippet historyRows(points: PriceHistoryPoint[])}
    <ul class="divide-y divide-plate">
      {#each points as point, index (point.fetched_at + ":" + index)}
        <li class="grid gap-2 py-2.5 first:pt-0 last:pb-0 sm:grid-cols-[minmax(0,10rem)_minmax(0,1fr)_minmax(0,1fr)] sm:gap-4">
          <div class="min-w-0">
            <p class="text-xs font-semibold text-night">{shortDateTime(point.fetched_at)}</p>
            {#if point.is_stale}
              <span class="mt-1 inline-flex text-[0.65rem] font-semibold text-brick">stale</span>
            {/if}
          </div>
          <div class="min-w-0">
            <p class="flex items-baseline justify-between gap-2 text-xs">
              <span class="text-steel">New</span>
              {#if point.unopened_cents !== null}
                <span class="price font-semibold text-night">{euro(point.unopened_cents)}</span>
              {:else}
                <span class="font-semibold text-night">Unknown</span>
              {/if}
            </p>
            {#if point.sealed_sources.length > 0}
              <div class="mt-0.5 space-y-0.5">
                {#each point.sealed_sources as value (value.source)}
                  <p class="flex items-baseline justify-between gap-2 text-[0.7rem] text-steel">
                    <span>{labelFor(value.source, value.label)}</span>
                    <span class="price text-night/75">{euro(value.cents)}</span>
                  </p>
                {/each}
              </div>
            {/if}
          </div>
          <div class="min-w-0">
            <p class="flex items-baseline justify-between gap-2 text-xs">
              <span class="text-steel">Used</span>
              {#if point.opened_cents !== null}
                <span class="price font-semibold text-night">{euro(point.opened_cents)}</span>
              {:else}
                <span class="font-semibold text-night">Unknown</span>
              {/if}
            </p>
            {#if point.opened_sources.length > 0}
              <div class="mt-0.5 space-y-0.5">
                {#each point.opened_sources as value (value.source)}
                  <p class="flex items-baseline justify-between gap-2 text-[0.7rem] text-steel">
                    <span>{labelFor(value.source, value.label)}</span>
                    <span class="price text-night/75">{euro(value.cents)}</span>
                  </p>
                {/each}
              </div>
            {/if}
          </div>
        </li>
      {/each}
    </ul>
  {/snippet}

  <section class="mt-4 overflow-hidden rounded-stud border-2 border-plate bg-white" aria-labelledby="kit-prices-title">
    <div class="flex flex-wrap items-center justify-between gap-2 border-b border-plate px-4 py-2.5">
      <div class="flex flex-wrap items-center gap-2">
        <h2 id="kit-prices-title" class="section-title">Market prices</h2>
        <span class="tag border-plate bg-stud px-1.5 py-0 text-[0.6rem] text-steel">
          {typical.windowDays}-day median
        </span>
      </div>
      {#if priceBusy || detailsBusy}
        <span class="flex items-center gap-1.5 text-xs font-medium text-[#b45309]" role="status">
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
          Refreshing…
        </span>
      {/if}
    </div>

    <div class="grid gap-4 px-4 py-4 lg:grid-cols-[minmax(0,15rem)_minmax(0,1fr)] lg:items-start">
      <div class="flex flex-col gap-2.5">
        <div class="grid grid-cols-2 gap-2 lg:grid-cols-1">
          <div class="rounded-stud border border-plate bg-stud/25 px-3 py-2">
            <p class="flex items-center gap-1.5 text-[0.65rem] font-bold uppercase tracking-[0.08em] text-steel">
              <span class="h-2 w-2 rounded-full bg-brick" aria-hidden="true"></span>
              New
              <span class="ml-auto font-medium normal-case tracking-normal">
                {typical.windowDays}-day median
              </span>
            </p>
            <p class="price mt-0.5 text-lg font-bold text-night">
              {#if typicalNew !== null}
                {euro(typicalNew)}
              {:else if typicalAsOf}
                <span class="text-xs font-semibold text-steel">Unknown</span>
              {:else}
                —
              {/if}
            </p>
            {#if typical.new.sources.length > 0}
              <div class="mt-1.5 flex flex-wrap gap-1">
                {#each typical.new.sources as source (source)}
                  <span class="rounded-stud border border-plate bg-white px-1.5 py-0.5 text-[0.6rem] font-semibold text-steel">
                    {source}
                  </span>
                {/each}
              </div>
            {/if}
          </div>

          <div class="rounded-stud border border-plate bg-stud/25 px-3 py-2">
            <p class="flex items-center gap-1.5 text-[0.65rem] font-bold uppercase tracking-[0.08em] text-steel">
              <span class="h-2 w-2 rounded-full bg-condComplete" aria-hidden="true"></span>
              Used
              <span class="ml-auto font-medium normal-case tracking-normal">
                {typical.windowDays}-day median
              </span>
            </p>
            <p class="price mt-0.5 text-lg font-bold text-night">
              {#if typicalUsed !== null}
                {euro(typicalUsed)}
              {:else if typicalAsOf}
                <span class="text-xs font-semibold text-steel">Unknown</span>
              {:else}
                —
              {/if}
            </p>
            {#if typical.used.sources.length > 0}
              <div class="mt-1.5 flex flex-wrap gap-1">
                {#each typical.used.sources as source (source)}
                  <span class="rounded-stud border border-plate bg-white px-1.5 py-0.5 text-[0.6rem] font-semibold text-steel">
                    {source}
                  </span>
                {/each}
              </div>
            {/if}
          </div>
        </div>
        <p class="text-[0.65rem] leading-relaxed text-steel">
          {#if typicalAsOf}
            Latest {shortDateTime(typicalAsOf)}{kit.market_is_stale ? " · stale" : ""}
            {#if typical.snapshots > 0}
              · {typical.snapshots} snapshot{typical.snapshots === 1 ? "" : "s"} in window
            {/if}
          {:else}
            No market price collected yet
          {/if}
        </p>
      </div>

      <div class="min-w-0">
        <div class="flex items-center justify-between gap-2">
          <span class="text-[0.65rem] font-semibold uppercase tracking-[0.08em] text-steel">
            Price trend
          </span>
          <span class="flex items-center gap-3 text-[0.65rem] text-steel">
            <span class="inline-flex items-center gap-1">
              <span class="h-2 w-2 rounded-full bg-brick" aria-hidden="true"></span>New
            </span>
            <span class="inline-flex items-center gap-1">
              <span class="h-2 w-2 rounded-full bg-condComplete" aria-hidden="true"></span>Used
            </span>
          </span>
        </div>
        <PriceHistoryChart points={priceHistory} />
      </div>
    </div>

    {#if priceHistory.length > 0}
      <details class="group border-t border-plate bg-stud/20">
        <summary
          class="flex cursor-pointer list-none items-center justify-between gap-2 px-4 py-2.5 marker:hidden [&::-webkit-details-marker]:hidden"
        >
          <span class="flex items-center gap-1.5">
            <svg
              viewBox="0 0 24 24"
              class="h-3 w-3 text-steel transition-transform group-open:rotate-90"
              fill="none"
              stroke="currentColor"
              stroke-width="2.5"
              aria-hidden="true"
            >
              <path d="m9 5 7 7-7 7" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
            <span class="section-title">Price history</span>
          </span>
          <span class="text-[0.65rem] text-steel">
            {priceHistory.length} snapshot{priceHistory.length === 1 ? "" : "s"}
          </span>
        </summary>
        <div class="px-4 pb-3">
          {@render historyRows(visibleHistory)}
          {#if historyPageCount > 1}
            <div class="mt-2 flex flex-wrap items-center justify-between gap-2 border-t border-plate pt-2 text-xs">
              <span class="text-steel">
                Page {currentHistoryPage} of {historyPageCount} · newest first
              </span>
              <div class="flex items-center gap-1.5">
                <button
                  type="button"
                  class="rounded-stud border border-plate bg-white px-2.5 py-1 text-xs font-semibold text-steel transition hover:bg-plate/30 disabled:opacity-40"
                  disabled={currentHistoryPage <= 1}
                  onclick={() => (historyPage = currentHistoryPage - 1)}
                >
                  Newer
                </button>
                <button
                  type="button"
                  class="rounded-stud border border-plate bg-white px-2.5 py-1 text-xs font-semibold text-steel transition hover:bg-plate/30 disabled:opacity-40"
                  disabled={currentHistoryPage >= historyPageCount}
                  onclick={() => (historyPage = currentHistoryPage + 1)}
                >
                  Older
                </button>
              </div>
            </div>
          {/if}
        </div>
      </details>
    {/if}
  </section>

  <div class="mt-6 flex items-center justify-between gap-3">
    <h2 class="section-title">Copies you own</h2>
    <button class="btn-accent" onclick={() => (copyForm = { open: true, copy: null })}>Add a copy</button>
  </div>

  {#if liveCopies.length === 0 && soldCopies.length === 0}
    <div class="card mt-2 text-center">
      <p class="text-sm text-steel">
        You have the set's details but no copy yet. Add one to count it in your collection.
      </p>
      <button class="btn-primary mt-3" onclick={() => (copyForm = { open: true, copy: null })}>Add a copy</button>
    </div>
  {:else}
    <ul class="mt-2 space-y-2">
      {#each liveCopies as copy (copy.id)}
        <li class="rounded-stud border-2 border-plate bg-white p-3">
          <div class="flex flex-wrap items-start justify-between gap-2">
            <div class="min-w-0">
              <div class="flex flex-wrap items-center gap-2">
                <span class="tag {conditionClasses(copy.condition)}">{conditionLabel(copy.condition)}</span>
                <span class="text-sm font-semibold text-night">
                  {copy.quantity} {copy.quantity === 1 ? "copy" : "copies"}
                </span>
                {#if copy.storage_location}
                  <span class="text-xs text-steel">in {copy.storage_location}</span>
                {/if}
              </div>
              <p class="mt-1 text-xs text-steel">
                {copyValueCaption(copy)}
                {#if copy.is_gift}
                  · gift{#if copy.effective_paid_cents !== null}{" "}(retail price {euro(copy.effective_paid_cents)} each){/if}
                {:else if copy.effective_paid_cents !== null}
                  · paid {euro(copy.effective_paid_cents)} each{copy.paid_source === "retail" ? " (retail price)" : ""}
                {/if}
                {#if copy.purchase_date}· {shortDate(copy.purchase_date)}{/if}
              </p>
              {#if copy.notes}<p class="mt-1 text-xs text-night/70">{copy.notes}</p>{/if}
            </div>
            <p class="price text-sm font-bold text-night">
              {copy.total_value_cents === null ? "—" : euro(copy.total_value_cents)}
            </p>
          </div>

          <div class="mt-2 flex flex-wrap gap-1.5 border-t border-plate pt-2">
            <button
              class="rounded-stud px-2 py-1 text-xs font-semibold text-steel hover:bg-plate/40 hover:text-night"
              onclick={() => (copyForm = { open: true, copy })}
            >
              Edit
            </button>
            <button
              class="rounded-stud px-2 py-1 text-xs font-semibold text-steel hover:bg-plate/40 hover:text-night"
              onclick={() => openSell(copy)}
            >
              Mark sold
            </button>
            <button
              class="rounded-stud px-2 py-1 text-xs font-semibold text-brick hover:bg-brick/10"
              onclick={() => askDeleteCopy(copy)}
            >
              Remove
            </button>
          </div>
        </li>
      {/each}
    </ul>

    {#if soldCopies.length > 0}
      <h2 class="section-title mt-6">Sold</h2>
      <p class="mt-1 text-xs text-steel">
        Kept as a ledger: these no longer count towards the collection's worth.
      </p>
      <ul class="mt-2 space-y-2">
        {#each soldCopies as copy (copy.id)}
          <li class="rounded-stud border-2 border-dashed border-plate bg-white/60 p-3">
            <div class="flex flex-wrap items-start justify-between gap-2">
              <div class="min-w-0">
                <p class="text-sm font-semibold text-night">
                  {copy.quantity} × {conditionLabel(copy.condition).toLowerCase()}
                </p>
                <p class="mt-0.5 text-xs text-steel">
                  Sold {shortDate(copy.sold_at)} for {euro(copy.sold_price_cents ?? 0)}
                  {#if copy.is_gift}
                    · gift{#if copy.effective_paid_cents !== null}{" "}(retail price {euro(copy.quantity * copy.effective_paid_cents)}){/if}
                  {:else if copy.effective_paid_cents !== null}
                    · paid {euro(copy.quantity * copy.effective_paid_cents)}{copy.paid_source === "retail" ? " (retail price)" : ""}
                  {/if}
                </p>
              </div>
              <button
                class="rounded-stud px-2 py-1 text-xs font-semibold text-steel hover:bg-plate/40 hover:text-night"
                onclick={() => askUnsell(copy)}
              >
                Put back
              </button>
            </div>
          </li>
        {/each}
      </ul>
      <p class="mt-2 text-right text-xs font-semibold text-steel">
        Total received: <span class="price text-night">{euro(soldTotal)}</span>
      </p>
    {/if}
  {/if}
{/if}

<KitFormModal open={showKitForm} kit={kit} onclose={() => (showKitForm = false)} />
<CopyFormModal
  open={copyForm.open}
  {kit}
  copy={copyForm.copy}
  onclose={async () => {
    copyForm = { open: false, copy: null };
    await load();
  }}
/>

<ConfirmModal
  open={!!pending}
  danger={pending?.danger ?? false}
  title={pending?.title ?? ""}
  subtitle={pending?.subtitle ?? ""}
  message={pending?.message ?? ""}
  confirmLabel={busy ? "Working…" : (pending?.confirmLabel ?? "")}
  cancelLabel="Cancel"
  {busy}
  onconfirm={runPending}
  oncancel={() => (pending = null)}
/>

<!-- Selling asks for a price, which ConfirmModal does not collect, so it gets its
     own small dialog rather than a prompt(). -->
{#if selling}
  <div class="fixed inset-0 z-[60] overflow-y-auto">
    <button
      type="button"
      class="fixed inset-0 cursor-default bg-night/40"
      aria-label="Cancel"
      onclick={() => (selling = null)}
    ></button>
    <div class="relative flex min-h-full items-center justify-center p-4">
      <div role="dialog" aria-modal="true" aria-labelledby="sell-title"
           class="relative w-full max-w-sm rounded-stud border-2 border-plate bg-white p-5 shadow-crisp">
        <h2 id="sell-title" class="text-xl">Mark as sold</h2>
        <p class="mt-0.5 text-sm font-semibold text-steel">
          {selling.quantity} × {kit?.set_number} · {conditionLabel(selling.condition).toLowerCase()}
        </p>
        <label class="label mt-4" for="sell-price">Sold for (€)</label>
        <input id="sell-price" class="field" inputmode="decimal" bind:value={salePrice} />
        <p class="mt-1 text-xs text-steel">
          It leaves your collection's worth but stays in the ledger for this set.
        </p>
        <div class="mt-4 flex justify-end gap-2">
          <button class="btn-ghost" disabled={busy} onclick={() => (selling = null)}>Cancel</button>
          <button class="btn-primary" disabled={busy} onclick={confirmSell}>
            {busy ? "Saving…" : "Mark sold"}
          </button>
        </div>
      </div>
    </div>
  </div>
{/if}

<datalist id="storage-suggestions">
  {#each [...new Set(copies.map((c) => c.storage_location).filter(Boolean))] as option (option)}
    <option value={option}></option>
  {/each}
</datalist>
