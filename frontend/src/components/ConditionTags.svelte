<script lang="ts">
  import { count } from "../lib/format";
  import { conditionClasses, conditionLabel } from "../lib/collection";
  import type { ConditionCount } from "../lib/types";

  // One tag per owned condition, in the order the API returns (sealed, complete,
  // built, incomplete). Counts appear only when the user owns more than one set,
  // so "Built ×2" never hides that a second copy is sealed or complete.
  let {
    conditions,
    ownedCount,
  }: {
    conditions: ConditionCount[];
    ownedCount: number;
  } = $props();

  const showCounts = $derived(ownedCount > 1);
</script>

{#if ownedCount > 0}
  <span class="inline-flex flex-wrap gap-1">
    {#each conditions as entry (entry.condition)}
      <span
        class="tag {conditionClasses(entry.condition)}"
        aria-label="{conditionLabel(entry.condition)}: {count(entry.copies)} {entry.copies === 1
          ? 'set'
          : 'sets'}"
      >
        {conditionLabel(entry.condition)}
        {#if showCounts}
          <span class="price opacity-80" aria-hidden="true">×{count(entry.copies)}</span>
        {/if}
      </span>
    {/each}
  </span>
{:else}
  <span class="tag border-plate bg-plate/40 text-steel">Not owned</span>
{/if}
