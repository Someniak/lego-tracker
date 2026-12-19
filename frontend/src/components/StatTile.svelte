<script lang="ts">
  // One Grafana-style stat panel for the dashboard board: a colour-coded label,
  // a large tabular value and a short muted footnote.
  let {
    value,
    label,
    hint = "",
    hintClass = "text-[#8e9299]",
    accent = "blue",
  }: {
    value: string;
    label: string;
    hint?: string;
    hintClass?: string;
    accent?: "amber" | "blue" | "green" | "purple" | "gray";
  } = $props();

  const ACCENTS = {
    amber: "bg-[#ff9830]",
    blue: "bg-[#5794f2]",
    green: "bg-[#73bf69]",
    purple: "bg-[#b877d9]",
    gray: "bg-[#8e9299]",
  } as const;
</script>

<section class="border border-[#2c3235] bg-[#181b1f] px-3 py-2.5">
  <div class="flex items-center gap-2">
    <span class="h-2 w-2 shrink-0 {ACCENTS[accent]}" aria-hidden="true"></span>
    <h2 class="truncate text-xs font-medium text-[#a3a8b0]">{label}</h2>
  </div>
  <p class="price mt-2 text-2xl leading-none font-semibold tabular-nums text-[#d8d9da]">{value}</p>
  {#if hint}
    <p class="mt-2 truncate text-xs {hintClass}">{hint}</p>
  {/if}
</section>
