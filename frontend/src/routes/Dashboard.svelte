<script lang="ts">
  import { link } from "../lib/router";
  import { stats } from "../lib/stores";
  import { count, euro, euroCompact } from "../lib/format";
  import { conditionClasses, conditionLabel, gain, themeShares } from "../lib/collection";
  import StatTile from "../components/StatTile.svelte";

  // The worth view: one page that answers "what do I have and what is it worth".
  // Every number here comes from the single /stats response, so the tiles can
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
        {count(s.total_pieces)} pieces across {count(s.kits)} sets and {count(s.parts_rows)} loose-part rows.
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
      <svg viewBox="0 0 24 24" class="h-5 w-5" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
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
  <!-- The headline: the two numbers the whole app exists to answer. -->
  <div class="mt-5 grid gap-3 sm:grid-cols-2">
    <div class="relative overflow-hidden rounded-stud border-2 border-brick bg-brick p-5 text-white shadow-crisp">
      <p class="text-xs font-semibold tracking-[0.14em] text-white/75 uppercase">Collection worth</p>
      <p class="mt-1 text-4xl leading-none font-bold tabular-nums">{euro(s.total_value_cents)}</p>
      <div class="mt-3 flex flex-wrap gap-x-4 gap-y-1 text-xs text-white/85">
        <span>{euro(s.kits_value_cents)} in kits</span>
        <span>{euro(s.parts_value_cents)} in loose parts</span>
      </div>
    </div>

    <div class="relative overflow-hidden rounded-stud border-2 border-plate bg-white p-5 shadow-crisp">
      <p class="text-xs font-semibold tracking-[0.14em] text-steel uppercase">Overall pieces</p>
      <p class="mt-1 text-4xl leading-none font-bold tabular-nums text-night">{count(s.total_pieces)}</p>
      <div class="mt-3 flex flex-wrap gap-x-4 gap-y-1 text-xs text-steel">
        <span>{count(s.kit_pieces)} in kits</span>
        <span>{count(s.part_pieces)} loose</span>
      </div>
    </div>
  </div>

  <div class="mt-3 grid grid-cols-2 gap-3 sm:grid-cols-4">
    <StatTile value={count(s.kits)} label="Sets" hint={`${count(s.copies)} boxes owned`} />
    <StatTile value={count(s.parts_rows)} label="Loose-part rows" hint={`${count(s.part_pieces)} pieces`} />
    <StatTile
      value={euroCompact(s.total_spent_cents)}
      label="Spent on kits"
      hint={s.total_spent_cents > 0 ? `${net >= 0 ? "up" : "down"} ${euroCompact(Math.abs(net))}` : "No prices recorded"}
      accent={net >= 0 ? "yellow" : "brick"}
    />
    <StatTile
      value={count(s.sold_count)}
      label="Sold"
      hint={s.sold_value_cents > 0 ? `${euroCompact(s.sold_value_cents)} received` : "Nothing sold"}
    />
  </div>

  {#if s.total_pieces === 0}
    <div class="card mt-5 text-center">
      <p class="text-sm text-steel">
        Add a kit or some loose parts and this page fills itself in.
      </p>
      <a href="/" use:link class="btn-primary mt-3">Go to the collection</a>
    </div>
  {:else}
    <div class="mt-6 grid gap-4 lg:grid-cols-2">
      <!-- Worth by theme, as a share of the kit collection. -->
      <section class="card">
        <h2 class="section-title">Worth by theme</h2>
        {#if s.themes.length === 0}
          <p class="mt-2 text-sm text-steel">No kits yet.</p>
        {:else}
          <ul class="mt-3 space-y-3">
            {#each s.themes as theme, index (theme.theme)}
              <li>
                <div class="flex items-baseline justify-between gap-2">
                  <span class="truncate text-sm font-semibold text-night" title={theme.theme}>{theme.theme}</span>
                  <span class="price shrink-0 text-sm font-semibold text-night">{euro(theme.value_cents)}</span>
                </div>
                <!-- The bar is the share of kit worth; the caption names the size
                     so a big-but-cheap theme is not misread. -->
                <div class="mt-1 h-2 w-full overflow-hidden rounded-stud bg-plate/50">
                  <div
                    class="h-full {index === 0 ? 'bg-brick' : 'bg-steel/70'}"
                    style="width: {shares[index] ?? 0}%"
                  ></div>
                </div>
                <p class="mt-0.5 text-xs text-steel">
                  {count(theme.kits)} set{theme.kits === 1 ? "" : "s"} · {count(theme.pieces)} pieces ·
                  {shares[index] ?? 0}% of kit worth
                </p>
              </li>
            {/each}
          </ul>
        {/if}
      </section>

      <!-- Condition breakdown: how much of the collection is still boxed. -->
      <section class="card">
        <h2 class="section-title">By condition</h2>
        {#if s.by_condition.length === 0}
          <p class="mt-2 text-sm text-steel">No copies recorded yet.</p>
        {:else}
          <ul class="mt-3 space-y-2">
            {#each s.by_condition as row (row.condition)}
              <li class="flex items-center justify-between gap-3 rounded-stud border border-plate px-3 py-2">
                <span class="tag {conditionClasses(row.condition)}">{conditionLabel(row.condition)}</span>
                <span class="ml-auto text-xs text-steel">
                  {count(row.copies)} box{row.copies === 1 ? "" : "es"}
                </span>
                <span class="price text-sm font-semibold text-night">{euro(row.value_cents)}</span>
              </li>
            {/each}
          </ul>
        {/if}

        {#if topTheme}
          <p class="mt-4 border-t border-plate pt-3 text-xs text-steel">
            Most of your worth is in <span class="font-semibold text-night">{topTheme.theme}</span>,
            at {shares[0] ?? 0}% of the kit collection.
          </p>
        {/if}
      </section>
    </div>

    {#if s.total_spent_cents > 0}
      <p class="mt-4 text-center text-xs text-steel">
        You have spent <span class="price font-semibold text-night">{euro(s.total_spent_cents)}</span>
        on the kits you still own, and they are worth
        <span class="price font-semibold {net >= 0 ? 'text-condSealed' : 'text-brick'}">{euro(s.total_value_cents)}</span>
        — {net >= 0 ? "a gain of" : "a drop of"}
        <span class="price font-semibold {net >= 0 ? 'text-condSealed' : 'text-brick'}">{euro(Math.abs(net))}</span>.
      </p>
    {/if}
  {/if}
{/if}
