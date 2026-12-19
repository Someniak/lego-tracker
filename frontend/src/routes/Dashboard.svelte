<script lang="ts">
  import { link } from "../lib/router";
  import { stats } from "../lib/stores";
  import { count, euro, euroCompact } from "../lib/format";
  import { conditionLabel, gain, themeShares } from "../lib/collection";
  import PriceOverview from "../components/PriceOverview.svelte";
  import StatTile from "../components/StatTile.svelte";

  // The collection board. Every number comes from the single /stats response,
  // so the stat strip, price split and breakdown panels cannot disagree.
  const s = $derived($stats);

  const shares = $derived(s ? themeShares(s.themes, s.kits_value_cents) : []);
  const net = $derived(s ? gain(s.total_value_cents, s.total_spent_cents) : 0);
  const topTheme = $derived(s && s.themes.length > 0 ? s.themes[0] : null);

  const CONDITION_COLORS: Record<string, string> = {
    sealed: "bg-[#73bf69]",
    complete: "bg-[#5794f2]",
    built: "bg-[#ff9830]",
    incomplete: "bg-[#b877d9]",
  };
</script>

<div class="rounded-stud border-2 border-[#2c3235] bg-[#111217] p-3 text-[#d8d9da] shadow-crisp sm:p-4">
  <header class="flex flex-wrap items-center justify-between gap-3 border-b border-[#2c3235] pb-3">
    <div class="flex flex-wrap items-baseline gap-x-3 gap-y-0.5">
      <h1 class="font-display text-xl tracking-tight text-[#f2cc0c]">Dashboard</h1>
      <p class="text-xs text-[#8e9299]">Collection overview</p>
    </div>

    <!-- A plain link, not `api.get`: the endpoint answers with a file, and the
         browser's own download handling is the shortest path to the user's
         Downloads folder. No `download` attribute on purpose — it would name the
         file `export.xlsx` and throw away the date-stamped name the backend sends
         in Content-Disposition. No `use:link` either, which would SPA-route it.
         Hidden until there is something to export. -->
    {#if s && s.total_pieces > 0}
      <a
        href="/api/export.xlsx"
        class="btn border-2 border-[#343a40] bg-[#22262b] text-[#d8d9da] hover:bg-[#2c3235]"
      >
        <svg viewBox="0 0 24 24" class="h-4 w-4" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
          <path d="M12 3v12" stroke-linecap="round" />
          <path d="m7 11 5 5 5-5" stroke-linecap="round" stroke-linejoin="round" />
          <path d="M4 20h16" stroke-linecap="round" />
        </svg>
        Export to Excel
      </a>
    {/if}
  </header>

  {#if !s}
    <p class="py-10 text-center text-sm text-[#8e9299]">Loading…</p>
  {:else if s.total_pieces === 0}
    <div class="px-6 py-10 text-center">
      <p class="text-sm text-[#8e9299]">Add a kit and this page fills itself in.</p>
      <a href="/" use:link class="btn-primary mt-3">Go to the collection</a>
    </div>
  {:else}
    <div class="mt-3 grid grid-cols-2 gap-2 sm:grid-cols-3 xl:grid-cols-5">
      <StatTile
        label="Collection worth"
        value={euro(s.total_value_cents)}
        hint={s.total_spent_known
          ? `${net >= 0 ? "Up" : "Down"} ${euro(Math.abs(net))} vs paid`
          : "Paid not recorded"}
        hintClass={s.total_spent_known
          ? net >= 0
            ? "text-[#73bf69]"
            : "text-[#f2495c]"
          : "text-[#8e9299]"}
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
      <PriceOverview />
    </div>

    <div class="mt-2 grid gap-2 lg:grid-cols-2">
      <section class="border border-[#2c3235] bg-[#181b1f]" aria-labelledby="theme-title">
        <header class="flex items-center justify-between gap-2 border-b border-[#2c3235] px-3 py-2">
          <h2 id="theme-title" class="text-sm font-semibold text-[#d8d9da]">Worth by theme</h2>
          <span class="text-xs text-[#8e9299]">{count(s.themes.length)} themes</span>
        </header>
        <div class="p-3">
          {#if s.themes.length === 0}
            <p class="text-sm text-[#8e9299]">No kits yet.</p>
          {:else}
            <ul class="space-y-3.5">
              {#each s.themes as theme, index (theme.theme)}
                <li>
                  <div class="flex items-baseline justify-between gap-2">
                    <span class="truncate text-xs text-[#d8d9da]" title={theme.theme}>{theme.theme}</span>
                    <span class="price shrink-0 text-xs font-semibold text-[#d8d9da]">
                      {euro(theme.value_cents)}
                    </span>
                  </div>
                  <div class="mt-1 h-1.5 w-full overflow-hidden bg-[#2c3235]">
                    <div class="h-full bg-[#5794f2]" style="width: {shares[index] ?? 0}%"></div>
                  </div>
                  <p class="mt-1 text-[0.7rem] text-[#8e9299]">
                    {count(theme.kits)} set{theme.kits === 1 ? "" : "s"} · {count(theme.pieces)} pieces ·
                    {shares[index] ?? 0}% of kit worth
                  </p>
                </li>
              {/each}
            </ul>
          {/if}
        </div>
      </section>

      <section class="border border-[#2c3235] bg-[#181b1f]" aria-labelledby="condition-title">
        <header class="flex items-center justify-between gap-2 border-b border-[#2c3235] px-3 py-2">
          <h2 id="condition-title" class="text-sm font-semibold text-[#d8d9da]">By condition</h2>
          <span class="text-xs text-[#8e9299]">{count(s.copies)} sets</span>
        </header>
        <div class="p-3">
          {#if s.by_condition.length === 0}
            <p class="text-sm text-[#8e9299]">No copies recorded yet.</p>
          {:else}
            <ul class="divide-y divide-[#2c3235]">
              {#each s.by_condition as row (row.condition)}
                <li class="flex items-center gap-3 py-2 first:pt-0 last:pb-0">
                  <span
                    class="h-2 w-2 shrink-0 {CONDITION_COLORS[row.condition] ?? 'bg-[#8e9299]'}"
                    aria-hidden="true"
                  ></span>
                  <span class="text-xs text-[#d8d9da]">{conditionLabel(row.condition)}</span>
                  <span class="ml-auto text-xs text-[#8e9299]">
                    {count(row.copies)} set{row.copies === 1 ? "" : "s"}
                  </span>
                  <span class="price w-20 text-right text-xs font-semibold text-[#d8d9da]">
                    {euro(row.value_cents)}
                  </span>
                </li>
              {/each}
            </ul>
          {/if}

          {#if topTheme}
            <p class="mt-3 border-t border-[#2c3235] pt-2.5 text-xs text-[#8e9299]">
              Most of your worth is in <span class="text-[#d8d9da]">{topTheme.theme}</span>, at
              {shares[0] ?? 0}% of the kit collection.
            </p>
          {/if}
        </div>
      </section>
    </div>
  {/if}
</div>
