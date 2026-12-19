<script lang="ts">
  import { fade, scale } from "svelte/transition";
  import { ApiError, api } from "../lib/api";
  import { flash, refresh } from "../lib/stores";
  import { centsToInput, parseEuroToCents, shortDate } from "../lib/format";
  import { CONDITIONS, type Condition, type Copy, type CopyInput, type Kit } from "../lib/types";

  // Add or edit one physical box. This is where money is recorded: what you paid,
  // what it is worth now, and — for a duplicate — how many identical ones you have.
  let {
    open = false,
    kit,
    copy = null,
    onclose,
  }: {
    open?: boolean;
    kit: Kit | null;
    /** The copy being edited, or null to add one. */
    copy?: Copy | null;
    onclose: () => void;
  } = $props();

  let condition = $state<Condition>("complete");
  let quantity = $state("1");
  let paid = $state("");
  let value = $state("");
  let purchased = $state("");
  let location = $state("");
  let notes = $state("");
  let error = $state("");
  let busy = $state(false);

  const editing = $derived(!!copy);

  // What a blank "Worth now" will resolve to: the latest collected market
  // estimate for this condition, else the set's retail price.
  const fallbackValue = $derived(
    condition === "sealed"
      ? (kit?.market_new_cents ?? kit?.retail_price_cents ?? null)
      : (kit?.market_used_cents ?? kit?.retail_price_cents ?? null),
  );

  const CONDITION_HINTS: Record<Condition, string> = {
    sealed: "Never opened, in the box.",
    complete: "Built or bagged, all pieces present.",
    built: "Currently on display.",
    incomplete: "Missing pieces or the box.",
  };

  $effect(() => {
    if (!open) return;
    error = "";
    if (copy) {
      condition = copy.condition;
      quantity = String(copy.quantity);
      paid = copy.purchase_price_recorded ? centsToInput(copy.purchase_price_cents) : "";
      value = copy.value_cents === null ? "" : centsToInput(copy.value_cents);
      purchased = copy.purchase_date ?? "";
      location = copy.storage_location;
      notes = copy.notes;
    } else {
      condition = "complete";
      quantity = "1";
      paid = "";
      value = "";
      purchased = "";
      location = "";
      notes = "";
    }
  });

  function intOf(raw: string, fallback: number): number {
    const n = Number.parseInt(raw, 10);
    return Number.isFinite(n) ? n : fallback;
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy || !kit) return;
    error = "";

    const paidBlank = paid.trim() === "";
    const paidCents = paidBlank ? null : parseEuroToCents(paid);
    if (!paidBlank && paidCents === null) {
      error = "That purchase price is not a valid amount.";
      return;
    }
    // An empty "worth" field means "not appraised yet", which is different from
    // zero: the backend falls back to the latest market estimate for the
    // condition, else the set's retail price. Sending 0 would claim it is worthless.
    const valueCents = value.trim() === "" ? null : parseEuroToCents(value);
    if (value.trim() !== "" && valueCents === null) {
      error = "That current value is not a valid amount.";
      return;
    }

    const payload: CopyInput = {
      condition,
      quantity: Math.max(1, intOf(quantity, 1)),
      purchase_price_cents: paidCents,
      purchase_date: purchased.trim() === "" ? null : purchased,
      value_cents: valueCents,
      storage_location: location.trim(),
      notes: notes.trim(),
    };

    busy = true;
    try {
      if (copy) {
        await api.patch<Copy>(`/copies/${copy.id}`, payload);
        flash("Copy updated.");
      } else {
        await api.post<Copy>(`/kits/${kit.id}/copies`, payload);
        flash(`Added ${payload.quantity > 1 ? `${payload.quantity} copies` : "a copy"} of ${kit.set_number}.`);
      }
      await refresh();
      onclose();
    } catch (err) {
      error = err instanceof ApiError ? err.message : "Could not save that copy.";
    } finally {
      busy = false;
    }
  }
</script>

{#if open && kit}
  <div class="fixed inset-0 z-[60] overflow-y-auto">
    <button
      type="button"
      class="fixed inset-0 cursor-default bg-night/40"
      aria-label="Close"
      onclick={onclose}
      transition:fade={{ duration: 110 }}
    ></button>
    <div class="relative flex min-h-full items-start justify-center p-4 sm:items-center">
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="copy-form-title"
        class="relative my-auto w-full max-w-lg rounded-stud border-2 border-plate bg-white p-5 shadow-crisp"
        in:scale={{ duration: 140, start: 0.96, opacity: 0 }}
        out:fade={{ duration: 110 }}
      >
        <h2 id="copy-form-title" class="text-xl">{editing ? "Edit copy" : "Add a copy"}</h2>
        <p class="mt-0.5 text-sm font-semibold text-steel">
          {kit.set_number} · {kit.name}
        </p>

        <form onsubmit={submit} class="mt-4 space-y-3">
          <div>
            <span class="label">Condition</span>
            <div class="grid grid-cols-2 gap-2 sm:grid-cols-4">
              {#each CONDITIONS as option (option)}
                <button
                  type="button"
                  aria-pressed={condition === option}
                  class="rounded-stud border-2 px-2 py-2 text-xs font-semibold transition
                         {condition === option
                    ? 'border-brick bg-brick/10 text-brick'
                    : 'border-plate bg-white text-steel hover:border-steel/40'}"
                  onclick={() => (condition = option)}
                >
                  {option.charAt(0).toUpperCase() + option.slice(1)}
                </button>
              {/each}
            </div>
            <p class="mt-1 text-xs text-steel">{CONDITION_HINTS[condition]}</p>
          </div>

          <div class="grid grid-cols-3 gap-3">
            <div>
              <label class="label" for="copy-qty">How many</label>
              <input id="copy-qty" class="field" type="number" min="1" bind:value={quantity} />
            </div>
            <div>
              <label class="label" for="copy-paid">Paid (€)</label>
              <input
                id="copy-paid"
                class="field"
                inputmode="decimal"
                bind:value={paid}
                placeholder={kit.retail_price_cents > 0 ? centsToInput(kit.retail_price_cents) : "299.99"}
              />
            </div>
            <div>
              <label class="label" for="copy-value">Worth now (€)</label>
              <input
                id="copy-value"
                class="field"
                inputmode="decimal"
                bind:value={value}
                placeholder={fallbackValue === null ? "—" : centsToInput(fallbackValue)}
              />
            </div>
          </div>
          <p class="-mt-1 text-xs text-steel">
            Leave “paid” blank to use the set's retail price, or enter 0 if you paid nothing. Leave “worth
            now” blank to use the latest collected market estimate for this condition, else the
            set's retail price.
            {#if kit.market_fetched_at}
              Market data as of {shortDate(kit.market_fetched_at)}{kit.market_is_stale ? " (stale)" : ""}.
            {/if}
            {#if quantity !== "1"}Every amount here is per copy; the totals multiply by {quantity}.{/if}
          </p>

          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="label" for="copy-date">Purchased on</label>
              <input id="copy-date" class="field" type="date" bind:value={purchased} />
            </div>
            <div>
              <label class="label" for="copy-location">Stored in</label>
              <input
                id="copy-location"
                class="field"
                bind:value={location}
                placeholder="Attic shelf B"
                list="storage-suggestions"
                autocomplete="off"
              />
            </div>
          </div>

          <div>
            <label class="label" for="copy-notes">Notes</label>
            <textarea id="copy-notes" class="field resize-none" rows="2" bind:value={notes}></textarea>
          </div>

          {#if error}
            <p class="rounded-stud border-2 border-brick/30 bg-brick/8 px-3 py-2 text-sm font-semibold text-brick" role="alert">
              {error}
            </p>
          {/if}

          <div class="flex justify-end gap-2 pt-1">
            <button type="button" class="btn-ghost" disabled={busy} onclick={onclose}>Cancel</button>
            <button type="submit" class="btn-primary" disabled={busy}>
              {busy ? "Saving…" : editing ? "Save changes" : "Add copy"}
            </button>
          </div>
        </form>
      </div>
    </div>
  </div>
{/if}
