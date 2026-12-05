<script lang="ts">
  import { fly } from "svelte/transition";
  import { toast } from "../lib/stores";
</script>

<!-- Feedback channel for every action: success and error both land here, never in
     a native alert(). aria-live so a screen reader hears the result. -->
{#if $toast}
  <div
    class="pointer-events-none fixed inset-x-0 bottom-0 z-[70] flex justify-center p-4
           pb-[max(1rem,env(safe-area-inset-bottom))]"
  >
    <div
      role="status"
      aria-live="polite"
      in:fly={{ y: 16, duration: 180 }}
      out:fly={{ y: 16, duration: 120 }}
      class="pointer-events-auto flex max-w-md items-start gap-3 rounded-stud border-2 px-4 py-3
             text-sm font-semibold shadow-plate
             {$toast.kind === 'err'
        ? 'border-brick/40 bg-white text-brick'
        : 'border-plate bg-white text-night'}"
    >
      <span
        class="mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-[0.7rem] text-white
               {$toast.kind === 'err' ? 'bg-brick' : 'bg-condSealed'}"
        aria-hidden="true"
      >
        {$toast.kind === "err" ? "!" : "✓"}
      </span>
      <span>{$toast.msg}</span>
    </div>
  </div>
{/if}
