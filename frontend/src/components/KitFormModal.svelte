<script lang="ts">
  import { fade, scale } from "svelte/transition";
  import { ApiError, api } from "../lib/api";
  import { flash, refresh } from "../lib/stores";
  import { centsToInput, parseEuroToCents } from "../lib/format";
  import type { CatalogSet, Kit, KitInput } from "../lib/types";
  import CatalogLookup from "./CatalogLookup.svelte";

  // Add or edit a catalog entry. One component for both: the fields are identical
  // and the only difference is whether a row is created or replaced.
  let {
    open = false,
    kit = null,
    onclose,
  }: {
    open?: boolean;
    /** The kit being edited, or null to add a new one. */
    kit?: Kit | null;
    onclose: () => void;
  } = $props();

  let setNumber = $state("");
  let name = $state("");
  let theme = $state("");
  let releaseYear = $state("");
  let pieceCount = $state("");
  let minifigCount = $state("");
  let retail = $state("");
  let notes = $state("");
  let error = $state("");
  let busy = $state(false);
  // Whether this instance has BrickLink credentials. Null until asked; until
  // then the lookup panel is not shown, so an instance without the integration
  // never renders a button that cannot work.
  let catalogReady = $state<boolean | null>(null);

  const editing = $derived(!!kit);

  // Reset the fields whenever the dialog opens, so reopening it for a different
  // kit (or the same one twice) never shows stale values.
  $effect(() => {
    if (!open) return;
    error = "";
    if (catalogReady === null) {
      api
        .get<{ configured: boolean }>("/catalog/status")
        .then((s) => (catalogReady = s.configured))
        .catch(() => (catalogReady = false));
    }
    if (kit) {
      setNumber = kit.set_number;
      name = kit.name;
      theme = kit.theme;
      releaseYear = kit.release_year ? String(kit.release_year) : "";
      pieceCount = String(kit.piece_count || "");
      minifigCount = String(kit.minifig_count || "");
      retail = centsToInput(kit.retail_price_cents);
      notes = kit.notes;
    } else {
      setNumber = "";
      name = "";
      theme = "";
      releaseYear = "";
      pieceCount = "";
      minifigCount = "";
      retail = "";
      notes = "";
    }
  });

  /**
   * Take the catalog's facts, keep the collector's own choices.
   *
   * BrickLink knows the piece count, the name, the year and its category. It
   * does not know what you paid, what you think it is worth, or how you group
   * your themes — so retail price and notes are never overwritten here, and the
   * theme only fills in when the field is still empty.
   */
  function applyCatalog(result: CatalogSet) {
    setNumber = result.kit.set_number;
    name = result.kit.name;
    pieceCount = String(result.kit.piece_count);
    minifigCount = String(result.kit.minifig_count);
    releaseYear = result.kit.release_year ? String(result.kit.release_year) : "";
    if (!theme.trim()) theme = result.suggested_theme;
    // The catalog's RRP is offered only when you have not recorded a price of
    // your own. Money you actually spent must never be replaced by a market
    // figure — that is the difference between a ledger and a wish.
    if (!retail.trim() && result.suggested_retail_cents) {
      retail = (result.suggested_retail_cents / 100).toFixed(2);
    }
    error = "";
  }

  function intOf(value: string): number {
    const n = Number.parseInt(value, 10);
    return Number.isFinite(n) && n > 0 ? n : 0;
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    error = "";

    const price = parseEuroToCents(retail);
    if (price === null) {
      error = "That retail price is not a valid amount.";
      return;
    }
    const year = releaseYear.trim() === "" ? null : intOf(releaseYear);

    const payload: KitInput = {
      set_number: setNumber.trim(),
      name: name.trim(),
      theme: theme.trim(),
      release_year: year,
      piece_count: intOf(pieceCount),
      minifig_count: intOf(minifigCount),
      retail_price_cents: price,
      notes: notes.trim(),
    };

    busy = true;
    try {
      if (kit) {
        await api.put<Kit>(`/kits/${kit.id}`, payload);
        flash(`Updated ${payload.set_number}.`);
      } else {
        await api.post<Kit>("/kits", payload);
        flash(`Added ${payload.set_number} to your collection.`);
      }
      await refresh();
      onclose();
    } catch (err) {
      error = err instanceof ApiError ? err.message : "Could not save that kit.";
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
        aria-labelledby="kit-form-title"
        class="relative my-auto w-full max-w-lg rounded-stud border-2 border-plate bg-white p-5 shadow-crisp"
        in:scale={{ duration: 140, start: 0.96, opacity: 0 }}
        out:fade={{ duration: 110 }}
      >
        <h2 id="kit-form-title" class="text-xl">{editing ? "Edit kit" : "Add a kit"}</h2>
        <p class="mt-0.5 text-sm text-steel">
          {editing
            ? "Changing the piece count or retail price changes the collection's totals."
            : "The set's own facts. What you paid and what it's worth go on the copy you own."}
        </p>

        <form onsubmit={submit} class="mt-4 space-y-3">
          <!-- Set number + name share a row: a set is identified by its number. -->
          <div class="grid grid-cols-[7rem_1fr] gap-3">
            <div>
              <label class="label" for="kit-number">Set number</label>
              <input
                id="kit-number"
                class="field font-mono"
                bind:value={setNumber}
                placeholder="10305"
                required
                autocomplete="off"
              />
            </div>
            <div>
              <label class="label" for="kit-name">Name</label>
              <input id="kit-name" class="field" bind:value={name} placeholder="Lion Knights' Castle" required />
            </div>
          </div>

          {#if catalogReady}
            <CatalogLookup {setNumber} disabled={busy} onapply={applyCatalog} />
          {/if}

          <div class="grid grid-cols-2 gap-3">
            <div>
              <label class="label" for="kit-theme">Theme</label>
              <input id="kit-theme" class="field" bind:value={theme} placeholder="Icons" list="theme-suggestions" />
            </div>
            <div>
              <label class="label" for="kit-year">Release year</label>
              <input
                id="kit-year"
                class="field"
                type="number"
                min="1949"
                max="2100"
                bind:value={releaseYear}
                placeholder="2022"
              />
            </div>
          </div>

          <div class="grid grid-cols-3 gap-3">
            <div>
              <label class="label" for="kit-pieces">Pieces</label>
              <input id="kit-pieces" class="field" type="number" min="0" bind:value={pieceCount} placeholder="4514" />
            </div>
            <div>
              <label class="label" for="kit-minifigs">Minifigs</label>
              <input id="kit-minifigs" class="field" type="number" min="0" bind:value={minifigCount} placeholder="22" />
            </div>
            <div>
              <label class="label" for="kit-retail">Retail (€)</label>
              <input id="kit-retail" class="field" inputmode="decimal" bind:value={retail} placeholder="399.99" />
            </div>
          </div>

          <div>
            <label class="label" for="kit-notes">Notes</label>
            <textarea id="kit-notes" class="field resize-none" rows="2" bind:value={notes}></textarea>
          </div>

          {#if error}
            <p class="rounded-stud border-2 border-brick/30 bg-brick/8 px-3 py-2 text-sm font-semibold text-brick" role="alert">
              {error}
            </p>
          {/if}

          <div class="flex justify-end gap-2 pt-1">
            <button type="button" class="btn-ghost" disabled={busy} onclick={onclose}>Cancel</button>
            <button type="submit" class="btn-primary" disabled={busy}>
              {busy ? "Saving…" : editing ? "Save changes" : "Add kit"}
            </button>
          </div>
        </form>
      </div>
    </div>
  </div>
{/if}
