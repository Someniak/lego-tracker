<script lang="ts">
  import { lightbox } from "../lib/stores";

  let closeButton = $state<HTMLButtonElement>();

  $effect(() => {
    if ($lightbox) closeButton?.focus();
  });

  function close(): void {
    const target = $lightbox?.returnTo ?? null;
    lightbox.set(null);
    if (target && target.isConnected) target.focus();
  }

  function onKey(event: KeyboardEvent): void {
    if (!$lightbox) return;
    if (event.key === "Escape") {
      event.preventDefault();
      close();
      return;
    }
    // One focusable control in this viewer: keep Tab from reaching the page
    // behind the modal.
    if (event.key === "Tab") {
      event.preventDefault();
      closeButton?.focus();
    }
  }
</script>

{#if $lightbox}
  <div
    class="fixed inset-0 z-[70] flex items-center justify-center overflow-hidden overscroll-none bg-night/90 p-4 sm:p-8"
    role="dialog"
    aria-modal="true"
    aria-label="Image preview"
    tabindex="-1"
    onclick={(event) => {
      event.stopPropagation();
      close();
    }}
    onkeydown={onKey}
  >
    <button
      bind:this={closeButton}
      type="button"
      class="absolute top-3 right-3 z-10 flex h-11 w-11 items-center justify-center rounded-stud border-2 border-white/20 bg-night/60 text-white transition hover:bg-white/15 focus-visible:outline-white"
      aria-label="Close image"
      onclick={(event) => {
        event.stopPropagation();
        close();
      }}
    >
      <svg viewBox="0 0 24 24" class="h-5 w-5" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true">
        <path d="m6 6 12 12M18 6 6 18" stroke-linecap="round" />
      </svg>
    </button>

    <button
      type="button"
      class="block max-h-full max-w-full cursor-zoom-out rounded-stud border-0 bg-transparent p-0 focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-white"
      aria-label="Close image preview"
      onclick={(event) => {
        event.stopPropagation();
        close();
      }}
    >
      <img
        src={$lightbox.src}
        alt={$lightbox.alt}
        draggable="false"
        class="max-h-[calc(100dvh-4rem)] max-w-full rounded-stud border-2 border-white/15 bg-white object-contain shadow-crisp select-none"
      />
    </button>
  </div>
{/if}
