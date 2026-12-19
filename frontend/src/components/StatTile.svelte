<script lang="ts">
  // One Grafana-style stat panel for the dashboard board: a colour-coded label,
  // a large tabular value and a short muted footnote.
  let {
    value,
    label,
    hint = "",
    hintClass = "text-steel",
    accent = "blue",
  }: {
    value: string;
    label: string;
    hint?: string;
    hintClass?: string;
    accent?: "amber" | "blue" | "green" | "purple" | "gray";
  } = $props();

  const ACCENTS = {
    amber: "bg-[#d97706]",
    blue: "bg-[#3274d9]",
    green: "bg-[#37872d]",
    purple: "bg-[#8f5bb8]",
    gray: "bg-[#7b8794]",
  } as const;
</script>

<section class="border border-plate bg-white px-3 py-2.5">
  <div class="flex items-center gap-2">
    <span class="h-2 w-2 shrink-0 {ACCENTS[accent]}" aria-hidden="true"></span>
    <h2 class="truncate text-xs font-medium text-steel">{label}</h2>
  </div>
  <p class="price mt-2 text-2xl leading-none font-semibold tabular-nums text-night">{value}</p>
  {#if hint}
    <p class="mt-2 truncate text-xs {hintClass}">{hint}</p>
  {/if}
</section>
