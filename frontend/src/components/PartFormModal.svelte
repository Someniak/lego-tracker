<script lang="ts">
  import { fade, scale } from "svelte/transition";
  import { ApiError, api } from "../lib/api";
  import { flash, parts, refresh } from "../lib/stores";
  import { centsToInput, parseEuroToCents } from "../lib/format";
  import type { Part, PartInput } from "../lib/types";

  // Add or edit a loose-part row. The unit value is what makes the worth
  // meaningful, so it gets a real field rather than being derived from anything.
  let {
    open = false,
    part = null,
    onclose,
  }: {
    open?: boolean;
    part?: Part | null;
    onclose: () => void;
  } = $props();

  let name = $state("");
  let color = $state("");
  let category = $state("");
  let partNumber = $state("");
  let quantity = $state("");
  let unitValue = $state("");
  let location = $state("");
  let notes = $state("");
  let error = $state("");
  let busy = $state(false);

  const editing = $derived(!!part);

  $effect(() => {
    if (!open) return;
    error = "";
    if (part) {
      name = part.name;
      color = part.color;
      category = part.category;
      partNumber = part.part_number;
      quantity = String(part.quantity);
      unitValue = centsToInput(part.unit_value_cents);
      location = part.storage_location;
      notes = part.notes;
    } else {
      name = "";
      color = "";
      category = "";
      partNumber = "";
      quantity = "";
      unitValue = "";
      location = "";
      notes = "";
    }
  });

  function intOf(raw: string): number {
    const n = Number.parseInt(raw, 10);
    return Number.isFinite(n) && n > 0 ? n : 0;
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    error = "";

    const unit = parseEuroToCents(unitValue);
    if (unit === null) {
      error = "That unit value is not a valid amount.";
      return;
    }

    const payload: PartInput = {
      part_number: partNumber.trim(),
      name: name.trim(),
      color: color.trim(),
      category: category.trim(),
      quantity: intOf(quantity),
      unit_value_cents: unit,
      storage_location: location.trim(),
      notes: notes.trim(),
    };

    busy = true;
    try {
      if (part) {
        await api.put<Part>(`/parts/${part.id}`, payload);
        flash("Pieces updated.");
      } else {
        await api.post<Part>("/parts", payload);
        flash(`Added ${payload.quantity} × ${payload.name}.`);
      }
      await refresh();
      onclose();
    } catch (err) {
      error = err instanceof ApiError ? err.message : "Could not save those pieces.";
    } finally {
      busy = false;
    }
  }
</script>

{#if open}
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
        aria-labelledby="part-form-title"
        class="relative my-auto w-full max-w-lg rounded-stud border-2 border-plate bg-white p-5 shadow-crisp"
        in:scale={{ duration: 140, start: 0.96, opacity: 0 }}
        out:fade={{ duration: 110 }}
      >
        <h2 id="part-form-title" class="text-xl">{editing ? "Edit pieces" : "Add loose pieces"}</h2>
        <p class="mt-0.5 text-sm text-steel">
          One kind of piece in one colour. Value is per piece, so the row's worth follows the quantity.
        </p>

        <form onsubmit={submit} class="mt-4 space-y-3">
          <div class="grid grid-cols-[1fr_1fr] gap-3">
            <div>
              <label class="label" for="part-name">Piece</label>
              <input id="part-name" class="field" bind:value={name} placeholder="Brick 2x4" required />
            </div>
            <div>
              <label class="label" for="part-color">Colour</label>
              <input id="part-color" class="field" bind:value={color} placeholder="Light Bluish Gray" />
            </div>
          </div>

          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="label" for="part-category">Category</label>
              <input
                id="part-category"
                class="field"
                bind:value={category}
                placeholder="Bricks"
                list="part-category-suggestions"
                autocomplete="off"
              />
            </div>
            <div>
              <label class="label" for="part-number">Part number</label>
              <input id="part-number" class="field font-mono" bind:value={partNumber} placeholder="3001" />
            </div>
          </div>

          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="label" for="part-qty">How many</label>
              <input id="part-qty" class="field" type="number" min="0" bind:value={quantity} placeholder="300" />
            </div>
            <div>
              <label class="label" for="part-value">Value each (€)</label>
              <input id="part-value" class="field" inputmode="decimal" bind:value={unitValue} placeholder="0.03" />
            </div>
          </div>

          <div>
            <label class="label" for="part-location">Stored in</label>
            <input id="part-location" class="field" bind:value={location} placeholder="Bin 12 · drawer 3" />
          </div>

          <div>
            <label class="label" for="part-notes">Notes</label>
            <textarea id="part-notes" class="field resize-none" rows="2" bind:value={notes}></textarea>
          </div>

          {#if error}
            <p class="rounded-stud border-2 border-brick/30 bg-brick/8 px-3 py-2 text-sm font-semibold text-brick" role="alert">
              {error}
            </p>
          {/if}

          <div class="flex justify-end gap-2 pt-1">
            <button type="button" class="btn-ghost" disabled={busy} onclick={onclose}>Cancel</button>
            <button type="submit" class="btn-primary" disabled={busy}>
              {busy ? "Saving…" : editing ? "Save changes" : "Add pieces"}
            </button>
          </div>
        </form>
      </div>
    </div>
  </div>
{/if}

<datalist id="part-category-suggestions">
  {#each [...new Set($parts.map((p) => p.category).filter(Boolean))] as option (option)}
    <option value={option}></option>
  {/each}
</datalist>
