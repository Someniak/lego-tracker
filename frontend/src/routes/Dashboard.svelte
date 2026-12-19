<script lang="ts">
  import { link } from "../lib/router";
  import { stats } from "../lib/stores";
  import { count, euro, euroCompact } from "../lib/format";
  import { conditionLabel, gain, themeShares } from "../lib/collection";
  import PriceOverview from "../components/PriceOverview.svelte";

  // The worth view: one page that answers "what do I have and what is it worth".
  // Every number here comes from the single /stats response, so the sections can
  // never contradict each other or the collection screen.
  const s = $derived($stats);

  const shares = $derived(s ? themeShares(s.themes, s.kits_value_cents) : []);
  const net = $derived(s ? gain(s.total_value_cents, s.total_spent_cents) : 0);
  // The biggest theme, for a one-line "most of it is X" summary.
  const topTheme = $derived(s && s.themes.length > 0 ? s.themes[0] : null);
</script>

<div class="flex flex-wrap items-start justify-between gap-3">
  <div>
    <h1 class="text-3xl text-brick">Dashboard</h1>
    <p class="mt-0.5 text-sm text-steel">
      {#if !s || s.total_pieces === 0}
        Nothing to total yet.
      {:else}
        {count(s.copies)} set{s.copies === 1 ? "" : "s"} · {count(s.total_pieces)} pieces
      {/if}
    </p>
  </div>

  <!-- A plain link, not `api.get`: the endpoint answers with a file, and the
       browser's own download handling is the shortest path to the user's
       Downloads folder. No `download` attribute on purpose — it would name the
       file `export.xlsx` and throw away the date-stamped name the backend sends
       in Content-Disposition. No `use:link` either, which would SPA-route it.
       Hidden until there is something to export, so the button never hands back
       an empty workbook on a fresh account. -->
  {#if s && s.total_pieces > 0}
    <a href="/api/export.xlsx" class="btn-ghost shrink-0">
      <svg viewBox="0 0 24 24" class="h-4 w-4" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
        <path d="M12 3v12" stroke-linecap="round" />
        <path d="m7 11 5 5 5-5" stroke-linecap="round" stroke-linejoin="round" />
        <path d="M4 20h16" stroke-linecap="round" />
      </svg>
      Export to Excel
    </a>
  {/if}
</div>

{#if !s}
  <p class="py-10 text-center text-sm text-steel">Loading…</p>
{:else}
  <!-- One ledger sheet, divided by rules instead of a grid of floating cards. -->
  <div class="mt-5 overflow-hidden rounded-stud border-2 border-plate bg-white shadow-crisp">
    {#if s.total_pieces === 0}
      <div class="px-6 py-10 text-center">
        <p class="text-sm text-steel">Add a kit and this page fills itself in.</p>
        <a href="/" use:link class="btn-primary mt-3">Go to the collection</a>
      </div>
    {:else}
      <section
        class="grid gap-6 px-5 py-6 sm:px-6 lg:grid-cols-[minmax(0,1.15fr)_minmax(0,1fr)] lg:items-start"
        aria-labelledby="worth-title"
      >
        <div>
          <h2 id="worth-title" class="text-sm font-medium text-steel">Collection worth</h2>
          <p class="price mt-1 text-4xl leading-none font-bold tracking-tight tabular-nums text-night">
            {euro(s.total_value_cents)}
          </p>
          <p class="mt-3 flex flex-wrap items-baseline gap-x-3 gap-y-1 text-sm text-steel">
            <span>
              Spent <span class="price text-night">{s.total_spent_known ? euro(s.total_spent_cents) : "—"}</span>
            </span>
            {#if s.total_spent_known}
              <span class="text-plate" aria-hidden="true">·</span>
              <span class="font-semibold {net >= 0 ? 'text-condSealed' : 'text-brick'}">
                {net >= 0 ? "Up" : "Down"} <span class="price">{euro(Math.abs(net))}</span>
              </span>
            {/if}
          </p>
        </div>

        <dl class="grid grid-cols-3 gap-4 border-t border-plate pt-4 lg:border-t-0 lg:border-l lg:pt-0 lg:pl-6">
          <div>
            <dt class="text-xs text-steel">Sets owned</dt>
            <dd class="price mt-1 text-xl leading-none font-semibold tabular-nums text-night">
              {count(s.copies)}
            </dd>
            <dd class="mt-1 text-xs text-steel">{count(s.kits)} unique set numbers</dd>
          </div>
          <div>
            <dt class="text-xs text-steel">Pieces</dt>
            <dd class="price mt-1 text-xl leading-none font-semibold tabular-nums text-night">
              {count(s.total_pieces)}
            </dd>
          </div>
          <div>
            <dt class="text-xs text-steel">Sold</dt>
            <dd class="price mt-1 text-xl leading-none font-semibold tabular-nums text-night">
              {count(s.sold_count)}
            </dd>
            <dd class="mt-1 text-xs text-steel">
              {s.sold_value_cents > 0 ? `${euroCompact(s.sold_value_cents)} received` : "Nothing sold"}
            </dd>
          </div>
        </dl>
      </section>

      <PriceOverview />

      <div class="grid border-t border-plate lg:grid-cols-2 lg:divide-x lg:divide-plate">
        <!-- Worth by theme, as a share of the kit collection. -->
        <section class="px-5 py-5 sm:px-6" aria-labelledby="theme-title">
          <h2 id="theme-title" class="text-base font-semibold text-night">Worth by theme</h2>
          {#if s.themes.length === 0}
            <p class="mt-2 text-sm text-steel">No kits yet.</p>
          {:else}
            <ul class="mt-3 space-y-4">
              {#each s.themes as theme, index (theme.theme)}
                <li>
                  <div class="flex items-baseline justify-between gap-2">
                    <span class="truncate text-sm font-medium text-night" title={theme.theme}>{theme.theme}</span>
                    <span class="price shrink-0 text-sm font-semibold text-night">{euro(theme.value_cents)}</span>
                  </div>
                  <!-- The bar is the share of kit worth; the caption names the size
                       so a big-but-cheap theme is not misread. -->
                  <div class="mt-1.5 h-1.5 w-full overflow-hidden bg-plate/60">
                    <div class="h-full bg-brick" style="width: {shares[index] ?? 0}%"></div>
                  </div>
                  <p class="mt-1 text-xs text-steel">
                    {count(theme.kits)} set{theme.kits === 1 ? "" : "s"} · {count(theme.pieces)} pieces ·
                    {shares[index] ?? 0}% of kit worth
                  </p>
                </li>
              {/each}
            </ul>
          {/if}
        </section>

        <!-- Condition breakdown: how much of the collection is still boxed. -->
        <section class="border-t border-plate px-5 py-5 sm:px-6 lg:border-t-0" aria-labelledby="condition-title">
          <h2 id="condition-title" class="text-base font-semibold text-night">By condition</h2>
          {#if s.by_condition.length === 0}
            <p class="mt-2 text-sm text-steel">No copies recorded yet.</p>
          {:else}
            <ul class="mt-2 divide-y divide-plate">
              {#each s.by_condition as row (row.condition)}
                <li class="flex items-baseline justify-between gap-3 py-2.5">
                  <span class="text-sm font-medium text-night">{conditionLabel(row.condition)}</span>
                  <span class="ml-auto text-xs text-steel">
                    {count(row.copies)} set{row.copies === 1 ? "" : "s"}
                  </span>
                  <span class="price text-sm font-semibold text-night">{euro(row.value_cents)}</span>
                </li>
              {/each}
            </ul>
          {/if}

          {#if topTheme}
            <p class="mt-3 border-t border-plate pt-3 text-xs text-steel">
              Most of your worth is in <span class="font-medium text-night">{topTheme.theme}</span>,
              at {shares[0] ?? 0}% of the kit collection.
            </p>
          {/if}
        </section>
      </div>
    {/if}
  </div>
{/if}
