<script lang="ts">
  // One statistic, the way the dashboard needs to read it: a number that is the
  // point of the tile, a label that qualifies it, and an optional footnote.
  let {
    value,
    label,
    hint = "",
    accent = "none",
  }: {
    value: string;
    /** What the number is. Kept short — the tile is scanned, not read. */
    label: string;
    /** A qualifying detail, e.g. "from 42 kits". */
    hint?: string;
    accent?: "none" | "brick" | "yellow";
  } = $props();

  // Solid class strings per accent, so Tailwind's source scan can see them.
  const bar = {
    none: "bg-plate",
    brick: "bg-brick",
    yellow: "bg-yellow",
  } as const;
</script>

<div class="relative overflow-hidden rounded-stud border-2 border-plate bg-white p-4 shadow-crisp">
  <!-- The accent bar reads as the top edge of a plate. -->
  <span class="absolute inset-x-0 top-0 h-1 {bar[accent]}" aria-hidden="true"></span>
  <p class="text-2xl leading-none font-bold tabular-nums text-night sm:text-[1.7rem]">{value}</p>
  <p class="mt-1.5 text-xs font-semibold text-steel">{label}</p>
  {#if hint}<p class="mt-0.5 text-xs text-steel/80">{hint}</p>{/if}
</div>
