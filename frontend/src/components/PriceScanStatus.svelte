<script lang="ts">
  import { count } from "../lib/format";
  import { refusedLine, rescanSummary, scanProgressPct, scanStatusLabel } from "../lib/pricing";
  import { priceScan, rescanAll } from "../lib/priceScan";
  import { stats } from "../lib/stores";

  // Shared live progress, final report and retry for a collection-wide price
  // scan. Rendered by the Collection page (where the action lives) and the
  // Dashboard's Current prices panel.
  const scan = $derived($priceScan);
  const scanPct = $derived(scanProgressPct(scan.status));
  const scanLabel = $derived(scanStatusLabel(scan.status));
  const s = $derived($stats);
</script>

{#if scan.scanning}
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
            {#if scan.status && scan.status.total > 0}
              {count(scan.status.completed)} / {count(scan.status.total)} sets
            {:else}
              Preparing…
            {/if}
          </p>
        </div>
        <p class="mt-0.5 text-xs text-steel">{scanLabel}</p>
        {#if scan.status && scan.status.active_sets.length > 0}
          <div class="mt-1 flex flex-wrap items-center gap-1.5 text-[0.7rem]" aria-label="Sets being queried">
            <span class="text-steel">Sets being queried:</span>
            {#each scan.status.active_sets as set (set.set_number)}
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
        {#if scan.status && scan.status.sources.length > 0}
          <div class="mt-1 flex flex-wrap items-center gap-1.5 text-[0.7rem] text-steel" aria-label="APIs queried">
            <span>APIs queried:</span>
            {#each scan.status.sources as source (source.id)}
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
          aria-valuemax={scan.status?.total || 0}
          aria-valuenow={scanPct === null ? undefined : scan.status?.completed || 0}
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
        {#if scan.status && scan.status.total > 0}
          <p class="mt-1 text-[0.7rem] text-steel">
            Refreshed {count(scan.status.refreshed)} · no price {count(scan.status.unpriced)} · failed
            {count(scan.status.failed)}
          </p>
        {/if}
      </div>
    </div>
  </div>
{:else if scan.error}
  <div class="mb-3 border-l-2 border-brick bg-brick/5 px-3 py-2" role="alert">
    <p class="text-xs font-semibold text-brick">{scan.error}</p>
    {#if s && s.kits > 0}
      <button class="btn-ghost mt-2 min-h-[36px] px-3 py-1 text-xs" onclick={rescanAll}>
        Try again
      </button>
    {/if}
  </div>
{:else if scan.report}
  <div
    class="mb-3 flex items-start gap-2.5 border-l-2 px-3 py-2 {scan.report.failed.length === 0 &&
    scan.report.refused.length === 0
      ? 'border-condSealed bg-condSealed/5'
      : 'border-brick bg-brick/5'}"
    role="status"
  >
    {#if scan.report.failed.length === 0 && scan.report.refused.length === 0}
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
        class="text-xs font-semibold {scan.report.failed.length === 0 &&
        scan.report.refused.length === 0
          ? 'text-condSealed'
          : 'text-brick'}"
      >
        {rescanSummary(scan.report)}
      </p>
      {#if scan.report.refused.length > 0}
        <p class="mt-1 text-xs text-steel">
          {refusedLine(scan.report.refused)} — those figures are averaged without {scan.report
            .refused.length === 1
            ? "it"
            : "them"}.
        </p>
      {/if}
      {#if scan.report.failed.length > 0}
        <ul class="mt-1 space-y-0.5">
          {#each scan.report.failed as failure (failure.set_number)}
            <li class="text-xs text-steel">
              <span class="price font-semibold text-night">{failure.set_number}</span> — {failure.message}
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  </div>
{/if}
