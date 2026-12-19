<script lang="ts">
  import { link } from "../lib/router";
  import { stats } from "../lib/stores";
  import { count, euro, euroCompact } from "../lib/format";
  import { conditionLabel, gain, themeShares } from "../lib/collection";
  import { signedPct } from "../lib/pricing";
  import PriceOverview from "../components/PriceOverview.svelte";
  import StatTile from "../components/StatTile.svelte";

  // The collection board. Every number comes from the single /stats response,
  // so the stat strip, price split and breakdown panels cannot disagree.
  const s = $derived($stats);

  const shares = $derived(s ? themeShares(s.themes, s.kits_value_cents) : []);
  const net = $derived(s ? gain(s.total_value_cents, s.total_spent_cents) : 0);
  const netPct = $derived(
    s && s.total_spent_known && s.total_spent_cents > 0
      ? Math.round((net / s.total_spent_cents) * 100)
      : null,
  );
  const topTheme = $derived(s && s.themes.length > 0 ? s.themes[0] : null);

  const CONDITION_COLORS: Record<string, string> = {
    sealed: "bg-condSealed",
    complete: "bg-condComplete",
    built: "bg-condBuilt",
    incomplete: "bg-condIncomplete",
  };

  let actionsOpen = $state(false);
  let actionsWrap = $state<HTMLDivElement>();
  let actionsButton = $state<HTMLButtonElement>();
  let priceOverview = $state<{ rescanAll: () => Promise<void> } | null>(null);
  let scanningPrices = $state(false);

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

  function startPriceRescan() {
    actionsOpen = false;
    void priceOverview?.rescanAll();
  }
</script>

<svelte:window onclick={onWindowClick} onkeydown={onWindowKey} />

<div class="rounded-stud border-2 border-plate bg-white p-3 text-night shadow-crisp sm:p-4">
  <header class="flex flex-wrap items-center justify-between gap-3 border-b border-plate pb-3">
    <div class="flex flex-wrap items-baseline gap-x-3 gap-y-0.5">
      <h1 class="font-display text-xl tracking-tight text-brick">Dashboard</h1>
      <p class="text-xs text-steel">Collection overview</p>
    </div>

    {#if s && s.total_pieces > 0}
      <div class="relative" bind:this={actionsWrap}>
        <button
          type="button"
          bind:this={actionsButton}
          class="btn-ghost"
          aria-haspopup="menu"
          aria-expanded={actionsOpen}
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
            aria-label="Dashboard actions"
          >
            <!-- A plain link, not `api.get`: the endpoint answers with a file,
                 and the browser's own download handling is the shortest path to
                 the Downloads folder. No `download` attribute on purpose — it
                 would name the file `export.xlsx` and throw away the date-stamped
                 name the backend sends in Content-Disposition. No `use:link`
                 either, which would SPA-route it. -->
            <a
              href="/api/export.xlsx"
              role="menuitem"
              class="flex w-full items-center gap-2.5 rounded-stud px-2.5 py-2 text-sm font-medium text-night transition hover:bg-stud/70"
              onclick={() => (actionsOpen = false)}
            >
              <svg
                viewBox="0 0 24 24"
                class="h-4 w-4 shrink-0 text-steel"
                fill="none"
                stroke="currentColor"
                stroke-width="2"
                aria-hidden="true"
              >
                <path d="M12 3v12" stroke-linecap="round" />
                <path d="m7 11 5 5 5-5" stroke-linecap="round" stroke-linejoin="round" />
                <path d="M4 20h16" stroke-linecap="round" />
              </svg>
              Export to Excel
            </a>

            <button
              type="button"
              role="menuitem"
              class="flex w-full items-center gap-2.5 rounded-stud px-2.5 py-2 text-left text-sm font-medium text-night transition hover:bg-stud/70 disabled:pointer-events-none disabled:opacity-50"
              disabled={scanningPrices}
              onclick={startPriceRescan}
            >
              <svg
                viewBox="0 0 24 24"
                class="h-4 w-4 shrink-0 text-steel {scanningPrices ? 'animate-spin motion-reduce:animate-none' : ''}"
                fill="none"
                stroke="currentColor"
                stroke-width="2"
                aria-hidden="true"
              >
                <path d="M20 11a8 8 0 1 0-2.3 6.3" stroke-linecap="round" />
                <path d="M20 5v6h-6" stroke-linecap="round" stroke-linejoin="round" />
              </svg>
              {scanningPrices ? "Updating prices…" : "Update prices"}
            </button>
          </div>
        {/if}
      </div>
    {/if}
  </header>

  {#if !s}
    <p class="py-10 text-center text-sm text-steel">Loading…</p>
  {:else if s.total_pieces === 0}
    <div class="px-6 py-10 text-center">
      <p class="text-sm text-steel">Add a kit and this page fills itself in.</p>
      <a href="/" use:link class="btn-primary mt-3">Go to the collection</a>
    </div>
  {:else}
    <div class="mt-3 grid grid-cols-2 gap-2 sm:grid-cols-3 xl:grid-cols-5">
      <StatTile
        label="Collection worth"
        value={euro(s.total_value_cents)}
        hint={s.total_spent_known
          ? `${net >= 0 ? "Up" : "Down"} ${euro(Math.abs(net))}${netPct !== null ? ` (${signedPct(netPct)})` : ""} vs paid`
          : "Paid not recorded"}
        hintClass={s.total_spent_known
          ? net >= 0
            ? "text-condSealed"
            : "text-brick"
          : "text-steel"}
        accent="amber"
      />
      <StatTile
        label="Spent on kits"
        value={s.total_spent_known ? euro(s.total_spent_cents) : "—"}
        hint="recorded price or retail"
        accent="blue"
      />
      <StatTile
        label="Sets owned"
        value={count(s.copies)}
        hint={`${count(s.kits)} unique set numbers`}
        accent="green"
      />
      <StatTile
        label="Pieces"
        value={count(s.total_pieces)}
        hint="across owned sets"
        accent="purple"
      />
      <StatTile
        label="Sold"
        value={count(s.sold_count)}
        hint={s.sold_value_cents > 0 ? `${euroCompact(s.sold_value_cents)} received` : "Nothing sold"}
        accent="gray"
      />
    </div>

    <div class="mt-2">
      <PriceOverview bind:this={priceOverview} bind:scanningAll={scanningPrices} />
    </div>

    <div class="mt-2 grid gap-2 lg:grid-cols-2">
      <section class="border border-plate bg-white" aria-labelledby="theme-title">
        <header class="flex items-center justify-between gap-2 border-b border-plate px-3 py-2">
          <h2 id="theme-title" class="text-sm font-semibold text-night">Worth by theme</h2>
          <span class="text-xs text-steel">{count(s.themes.length)} themes</span>
        </header>
        <div class="p-3">
          {#if s.themes.length === 0}
            <p class="text-sm text-steel">No kits yet.</p>
          {:else}
            <ul class="space-y-3.5">
              {#each s.themes as theme, index (theme.theme)}
                <li>
                  <div class="flex items-baseline justify-between gap-2">
                    <span class="truncate text-xs text-night" title={theme.theme}>{theme.theme}</span>
                    <span class="price shrink-0 text-xs font-semibold text-night">
                      {euro(theme.value_cents)}
                    </span>
                  </div>
                  <div class="mt-1 h-1.5 w-full overflow-hidden bg-plate/60">
                    <div class="h-full bg-[#3274d9]" style="width: {shares[index] ?? 0}%"></div>
                  </div>
                  <p class="mt-1 text-[0.7rem] text-steel">
                    {count(theme.kits)} set{theme.kits === 1 ? "" : "s"} · {count(theme.pieces)} pieces ·
                    {shares[index] ?? 0}% of kit worth
                  </p>
                </li>
              {/each}
            </ul>
          {/if}
        </div>
      </section>

      <section class="border border-plate bg-white" aria-labelledby="condition-title">
        <header class="flex items-center justify-between gap-2 border-b border-plate px-3 py-2">
          <h2 id="condition-title" class="text-sm font-semibold text-night">By condition</h2>
          <span class="text-xs text-steel">{count(s.copies)} sets</span>
        </header>
        <div class="p-3">
          {#if s.by_condition.length === 0}
            <p class="text-sm text-steel">No copies recorded yet.</p>
          {:else}
            <ul class="divide-y divide-plate">
              {#each s.by_condition as row (row.condition)}
                <li class="flex items-center gap-3 py-2 first:pt-0 last:pb-0">
                  <span
                    class="h-2 w-2 shrink-0 {CONDITION_COLORS[row.condition] ?? 'bg-steel'}"
                    aria-hidden="true"
                  ></span>
                  <span class="text-xs text-night">{conditionLabel(row.condition)}</span>
                  <span class="ml-auto text-xs text-steel">
                    {count(row.copies)} set{row.copies === 1 ? "" : "s"}
                  </span>
                  <span class="price w-20 text-right text-xs font-semibold text-night">
                    {euro(row.value_cents)}
                  </span>
                </li>
              {/each}
            </ul>
          {/if}

          {#if topTheme}
            <p class="mt-3 border-t border-plate pt-2.5 text-xs text-steel">
              Most of your worth is in <span class="text-night">{topTheme.theme}</span>, at
              {shares[0] ?? 0}% of the kit collection.
            </p>
          {/if}
        </div>
      </section>
    </div>
  {/if}
</div>
