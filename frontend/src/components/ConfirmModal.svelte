<script lang="ts">
  import { fade, scale } from "svelte/transition";

  // Reusable confirmation dialog. Presentation only: the caller owns `open` and
  // supplies labels + the confirm/cancel callbacks, so it can back any
  // destructive action (delete a kit, remove a copy, mark a set sold).
  //
  // Native confirm() is never used: it cannot be styled, it blocks the thread,
  // and it looks like a browser warning rather than part of the app.
  let {
    open = false,
    title = "",
    subtitle = "",
    message = "",
    confirmLabel = "",
    cancelLabel = "Cancel",
    danger = false,
    busy = false,
    onconfirm,
    oncancel,
  }: {
    open?: boolean;
    title?: string;
    /** WHICH record is about to change; a dialog that does not name its object
     * makes the user confirm from memory. */
    subtitle?: string;
    message?: string;
    confirmLabel?: string;
    cancelLabel?: string;
    danger?: boolean;
    /** The caller's action is in flight. Locks both buttons so a double-tap
     * cannot fire it twice. */
    busy?: boolean;
    onconfirm: () => void;
    oncancel: () => void;
  } = $props();

  let confirmBtn = $state<HTMLButtonElement>();

  const reducedMotion =
    typeof window !== "undefined" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const panelIn = { duration: reducedMotion ? 0 : 140, start: 0.96, opacity: 0 };
  const backdrop = { duration: reducedMotion ? 0 : 110 };

  // Focus into the dialog when it opens, and reset on close so the next open
  // does not inherit a stale focus target.
  $effect(() => {
    if (open) confirmBtn?.focus();
  });

  function onKey(e: KeyboardEvent) {
    if (open && e.key === "Escape") oncancel();
  }
</script>

<svelte:window onkeydown={onKey} />

{#if open}
  <div class="fixed inset-0 z-[60] overflow-y-auto">
    <!-- A real button as the backdrop, so closing by clicking outside is
         keyboard-reachable and announced. -->
    <button
      type="button"
      class="fixed inset-0 cursor-default bg-night/40"
      aria-label={cancelLabel}
      onclick={oncancel}
      transition:fade={backdrop}
    ></button>
    <div class="relative flex min-h-full items-center justify-center p-4">
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="confirm-modal-title"
        class="relative w-full max-w-sm rounded-stud border-2 border-plate bg-white p-5 shadow-crisp"
        in:scale={panelIn}
        out:fade={backdrop}
      >
        <h2 id="confirm-modal-title" class="text-xl">{title}</h2>
        {#if subtitle}
          <p class="mt-0.5 truncate text-sm font-semibold text-steel" title={subtitle}>{subtitle}</p>
        {/if}
        {#if message}<p class="mt-2 text-sm text-night/80">{message}</p>{/if}

        <div class="mt-5 flex justify-end gap-2">
          <button class="btn-ghost min-h-[44px]" disabled={busy} onclick={oncancel}>
            {cancelLabel}
          </button>
          <button
            bind:this={confirmBtn}
            class="min-h-[44px] {danger ? 'btn-danger' : 'btn-primary'}"
            class:opacity-60={busy}
            disabled={busy}
            onclick={onconfirm}
          >
            {confirmLabel}
          </button>
        </div>
      </div>
    </div>
  </div>
{/if}
