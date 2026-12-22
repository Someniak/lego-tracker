<script lang="ts">
  import { count } from "../lib/format";
  import { conditionClasses, conditionLabel } from "../lib/collection";
  import type { ConditionCount } from "../lib/types";

  // One tag per owned condition, in the order the API returns (sealed, complete,
  // built, incomplete). Every tag carries its own ×N count so the Collection list
  // can fold the owned quantity and condition into one column, and "Built ×2"
  // never hides that a second copy is sealed or complete.
  let {
    conditions,
    ownedCount,
  }: {
    conditions: ConditionCount[];
    ownedCount: number;
  } = $props();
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
        <span class="price opacity-80" aria-hidden="true">×{count(entry.copies)}</span>
      </span>
    {/each}
  </span>
{:else}
  <span class="tag border-plate bg-plate/40 text-steel">Not owned</span>
{/if}
