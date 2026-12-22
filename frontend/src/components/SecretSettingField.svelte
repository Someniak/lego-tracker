<script lang="ts">
  import type { SecretStatus } from "../lib/types";

  // One write-only credential field: a blank input (never prefilled from the
  // server), a configured/source badge, and an explicit remove action when the
  // value is saved in the app and can be cleared back to the environment.
  let {
    id,
    label,
    status,
    value = $bindable(""),
    disabled = false,
    multiline = false,
    placeholder = "",
    removeLabel = "Remove",
    onremove,
  }: {
    id: string;
    label: string;
    status: SecretStatus;
    value?: string;
    disabled?: boolean;
    multiline?: boolean;
    placeholder?: string;
    removeLabel?: string;
    onremove?: () => void;
  } = $props();

  const configuredPlaceholder = $derived(
    placeholder ||
      (status.configured
        ? "Saved key is hidden — type a new key to replace it"
        : "Paste the key"),
  );

  const badgeText = $derived.by(() => {
    if (!status.configured) return "Not configured";
    const base = status.source === "app" ? "Saved in app" : "From environment";
    if (status.count === undefined) return base;
    return `${base} · ${status.count} key${status.count === 1 ? "" : "s"}`;
  });

  const badgeClass = $derived.by(() => {
    if (!status.configured) return "border-plate bg-stud text-steel";
    return status.source === "app"
      ? "border-condSealed/40 bg-condSealed/10 text-condSealed"
      : "border-condComplete/40 bg-condComplete/10 text-condComplete";
  });
</script>

<div class="min-w-0">
  <div class="mb-1 flex flex-wrap items-center justify-between gap-x-2 gap-y-1">
    <label class="label mb-0" for={id}>{label}</label>
    <div class="flex flex-wrap items-center gap-2">
      <span class="tag {badgeClass}">{badgeText}</span>
      {#if status.source === "app" && onremove}
        <button
          type="button"
          class="text-xs font-semibold text-brick underline disabled:opacity-50"
          {disabled}
          onclick={onremove}
        >
          {removeLabel}
        </button>
      {/if}
    </div>
  </div>
  {#if multiline}
    <textarea
      {id}
      class="field resize-y font-mono"
      rows="2"
      bind:value={value}
      placeholder={configuredPlaceholder}
      autocomplete="off"
      autocapitalize="off"
      spellcheck="false"
      {disabled}
    ></textarea>
  {:else}
    <input
      {id}
      class="field"
      type="password"
      bind:value={value}
      placeholder={configuredPlaceholder}
      autocomplete="off"
      spellcheck="false"
      {disabled}
    />
  {/if}
</div>
