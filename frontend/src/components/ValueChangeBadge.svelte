<script lang="ts">
  import { euro } from "../lib/format";
  import { gainLine, signedPct } from "../lib/pricing";
  import type { ValueChange } from "../lib/collection";

  let { change }: { change: ValueChange | null } = $props();

  const TONE_CLASSES = {
    up: "bg-condSealed/12 text-condSealed",
    down: "bg-brick/12 text-brick",
    flat: "bg-plate/70 text-steel",
  } as const;
</script>

{#if change}
  <span
    class="inline-flex items-center gap-1 rounded-stud px-1.5 leading-5 whitespace-nowrap text-xs font-semibold {TONE_CLASSES[change.tone]}"
    title="{gainLine(change.deltaCents, change.pct)} vs Paid"
  >
    {#if change.tone === "up"}
      <svg
        viewBox="0 0 24 24"
        class="h-3.5 w-3.5"
        fill="none"
        stroke="currentColor"
        stroke-width="2.5"
        aria-hidden="true"
      >
        <path d="M12 19V5M5 12l7-7 7 7" stroke-linecap="round" stroke-linejoin="round" />
      </svg>
    {:else if change.tone === "down"}
      <svg
        viewBox="0 0 24 24"
        class="h-3.5 w-3.5 rotate-180"
        fill="none"
        stroke="currentColor"
        stroke-width="2.5"
        aria-hidden="true"
      >
        <path d="M12 19V5M5 12l7-7 7 7" stroke-linecap="round" stroke-linejoin="round" />
      </svg>
    {/if}
    {#if change.deltaCents > 0}
      <span class="price">+{euro(change.deltaCents)}</span>
    {:else if change.deltaCents < 0}
      <span class="price">−{euro(Math.abs(change.deltaCents))}</span>
    {:else}
      <span class="price">€0.00</span>
    {/if}
    {#if change.pct !== null}
      <span class="price opacity-80">({signedPct(change.pct)})</span>
    {/if}
    <span class="sr-only">{gainLine(change.deltaCents, change.pct)} versus Paid</span>
  </span>
{/if}
