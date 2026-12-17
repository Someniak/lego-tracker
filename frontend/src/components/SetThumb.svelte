<script lang="ts">
  import { setImagePath } from "../lib/api";

  // A set's box picture, served from our own origin (the backend stores the
  // bytes, so this never hotlinks a CDN and works offline).
  //
  // Many sets genuinely have no picture — a promo, a very old set, a number the
  // CDNs never photographed. A broken-image icon on a collection grid would look
  // like a bug, so a miss falls back to a brick glyph. That fallback is
  // remembered per set, so a known-imageless set is not re-requested on every
  // render.
  let {
    setNumber,
    name = "",
    size = "card",
    /** Show the name as the alt text; off where the name is already beside it. */
    alt = true,
  }: {
    setNumber: string;
    name?: string;
    /** `card` fills its container (collection grid); `thumb` is a fixed square;
     * `row` is the compact square a list line uses. */
    size?: "card" | "thumb" | "row";
    alt?: boolean;
  } = $props();

  let failed = $state(false);

  const src = $derived(setNumber.trim() ? setImagePath(setNumber) : "");

  // A new set number means a new picture: clear a previous failure rather than
  // carrying it onto a different box.
  $effect(() => {
    if (setNumber) failed = false;
  });

  const box = $derived(
    size === "card" ? "aspect-[4/3] w-full" : size === "row" ? "h-10 w-10 shrink-0" : "h-20 w-20 shrink-0",
  );
</script>

{#if src && !failed}
  <img
    {src}
    alt={alt ? name : ""}
    class="{box} rounded-stud border border-plate bg-white object-contain"
    loading="lazy"
    decoding="async"
    onerror={() => (failed = true)}
  />
{:else}
  <span
    class="{box} flex items-center justify-center rounded-stud border border-plate bg-stud/60 text-plate"
    aria-hidden="true"
  >
    <svg viewBox="0 0 24 24" class="h-1/3 w-1/3" fill="currentColor">
      <rect x="2" y="9" width="20" height="12" rx="1" />
      <rect x="5" y="4" width="5" height="5" rx="1" />
      <rect x="14" y="4" width="5" height="5" rx="1" />
    </svg>
  </span>
{/if}
