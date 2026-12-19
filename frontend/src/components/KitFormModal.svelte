<script lang="ts">
  import { fade, scale } from "svelte/transition";
  import { ApiError, api } from "../lib/api";
  import { flash, refresh } from "../lib/stores";
  import { centsToInput, count, euro, parseEuroToCents } from "../lib/format";
  import {
    CONDITIONS,
    type CatalogSet,
    type Condition,
    type Copy,
    type CopyInput,
    type Kit,
    type KitInput,
  } from "../lib/types";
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
  // Whether the catalog is available on this instance. Null until asked; until
  // then the lookup panel is not shown, so an unreachable catalog never renders
  // a button that cannot work.
  let catalogReady = $state<boolean | null>(null);
  // Add kit is a two-step wizard: lookup first, then details. Catalog facts stay
  // read-only unless a Fetch details attempt recovers nothing; editing an
  // existing kit stays directly editable.
  let step = $state<"lookup" | "details">("lookup");
  let manualDetails = $state(false);
  let lookupPanel = $state<{ lookup: (refresh?: boolean) => Promise<void> } | null>(null);
  const editing = $derived(!!kit);
  const detailsLocked = $derived(!editing && catalogReady !== false && !manualDetails);

  // Optional first copy. Registering a set you own should not stop at the
  // catalog facts and send you to the kit page for the box; but a kit without a
  // copy is still a real state (the set is catalogued, not owned), so the
  // section can be switched off. Only shown while adding: copies are managed on
  // the kit page when editing.
  let withCopy = $state(false);
  let copyDetails = $state(false);
  let copyCondition = $state<Condition>("complete");
  let copyQuantity = $state("1");
  let copyPaid = $state("");
  let copyWorth = $state("");
  let copyPurchased = $state("");
  let copyLocation = $state("");
  let copyNotes = $state("");
  // Latest collected market hints, used only for the copy-worth placeholder.
  let marketNewCents = $state<number | null>(null);
  let marketUsedCents = $state<number | null>(null);

  const copyWorthPlaceholder = $derived.by(() => {
    const market = copyCondition === "sealed" ? marketNewCents : marketUsedCents;
    if (market !== null) return (market / 100).toFixed(2);
    return retail || "Retail";
  });
  // Say what the button will do: a kit plus its first copy is one action here,
  // even though it is two requests.
  const submitLabel = $derived(
    editing ? "Save changes" : !withCopy ? "Add kit" : copyQty() > 1 ? "Add kit + copies" : "Add kit + copy",
  );

  // Reset the fields whenever the dialog opens, so reopening it for a different
  // kit (or the same one twice) never shows stale values.
  $effect(() => {
    if (!open) return;
    error = "";
    manualDetails = false;
    step = kit ? "details" : "lookup";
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
      marketNewCents = kit.market_new_cents;
      marketUsedCents = kit.market_used_cents;
    } else {
      setNumber = "";
      name = "";
      theme = "";
      releaseYear = "";
      pieceCount = "";
      minifigCount = "";
      retail = "";
      notes = "";
      withCopy = false;
      copyDetails = false;
      copyCondition = "complete";
      copyQuantity = "1";
      copyPaid = "";
      copyWorth = "";
      copyPurchased = "";
      copyLocation = "";
      copyNotes = "";
      marketNewCents = null;
      marketUsedCents = null;
    }
  });

  /**
   * Take the catalog's facts, keep the collector's own choices.
   *
   * The configured catalog provider supplies the piece count, name, year and
   * category. It does not know what you paid, what you think it is worth, or
   * how you group your themes — so retail price and notes are never overwritten
   * here, and the theme only fills in when the field is still empty.
   */
  function applyCatalog(result: CatalogSet) {
    manualDetails = false;
    step = "details";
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
    marketNewCents = result.market_value_new_cents;
    marketUsedCents = result.market_value_used_cents;
    error = "";
  }

  function intOf(value: string): number {
    const n = Number.parseInt(value, 10);
    return Number.isFinite(n) && n > 0 ? n : 0;
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    // Enter in the lookup step must never submit an empty kit form; it triggers
    // Fetch details from the input keydown instead.
    if (!editing && step === "lookup") return;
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

    // Validate the optional copy before creating the kit. A bad amount must not
    // leave a kit behind whose copy the user then has to clean up.
    let copyPayload: CopyInput | null = null;
    if (!kit && withCopy) {
      const paidBlank = copyPaid.trim() === "";
      const paidCents = paidBlank ? null : parseEuroToCents(copyPaid);
      if (!paidBlank && paidCents === null) {
        error = "The copy's purchase price is not a valid amount.";
        return;
      }
      const worthCents = copyWorth.trim() === "" ? null : parseEuroToCents(copyWorth);
      if (copyWorth.trim() !== "" && worthCents === null) {
        error = "The copy's current value is not a valid amount.";
        return;
      }
      copyPayload = {
        condition: copyCondition,
        quantity: copyQty(),
        purchase_price_cents: paidCents,
        purchase_date: copyPurchased.trim() === "" ? null : copyPurchased,
        value_cents: worthCents,
        storage_location: copyLocation.trim(),
        notes: copyNotes.trim(),
      };
    }

    busy = true;
    try {
      if (kit) {
        await api.put<Kit>(`/kits/${kit.id}`, payload);
        flash(`Updated ${payload.set_number}.`);
      } else {
        const created = await api.post<Kit>("/kits", payload);
        if (copyPayload) {
          try {
            await api.post<Copy>(`/kits/${created.id}/copies`, copyPayload);
            flash(
              `Added ${payload.set_number} and ${copyPayload.quantity === 1 ? "a copy" : `${copyPayload.quantity} copies`}.`,
            );
          } catch (err) {
            // The kit is already saved, so do not imply the whole submit failed:
            // resubmitting would now collide with its set number.
            flash(
              `${payload.set_number} was added, but its copy was not: ${
                err instanceof ApiError ? err.message : "unknown error"
              } — add it from the kit page.`,
              "err",
            );
          }
        } else {
          flash(`Added ${payload.set_number} to your collection.`);
        }
      }
      await refresh();
      onclose();
    } catch (err) {
      error = err instanceof ApiError ? err.message : "Could not save that kit.";
    } finally {
      busy = false;
    }
  }

  /** Quantity is a count, so a cleared or invalid field means one, not zero. */
  function copyQty(): number {
    const n = Number.parseInt(copyQuantity, 10);
    return Number.isFinite(n) && n > 0 ? n : 1;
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
        class="relative my-auto w-full {editing ? 'max-w-lg' : 'max-w-md'} rounded-stud border-2 border-plate bg-white p-5 shadow-crisp"
        in:scale={{ duration: 140, start: 0.96, opacity: 0 }}
        out:fade={{ duration: 110 }}
      >
        <h2 id="kit-form-title" class="text-xl">{editing ? "Edit kit" : "Add a kit"}</h2>
        {#if editing}
          <p class="mt-0.5 text-sm text-steel">
            Changing the piece count or retail price changes the collection's totals.
          </p>
        {:else}
          <ol class="mt-3 flex items-center gap-2 text-xs font-semibold" aria-label="Add kit steps">
            <li
              class="flex items-center gap-1.5 {step === 'lookup' ? 'text-brick' : 'text-steel'}"
              aria-current={step === "lookup" ? "step" : undefined}
            >
              <span
                class="flex h-5 w-5 shrink-0 items-center justify-center rounded-stud border-2 text-[0.65rem]
                       {step === 'lookup'
                  ? 'border-brick bg-brick text-white'
                  : 'border-plate bg-white text-steel'}"
              >
                1
              </span>
              Find set
            </li>
            <span class="h-px min-w-4 flex-1 bg-plate" aria-hidden="true"></span>
            <li
              class="flex items-center gap-1.5 {step === 'details' ? 'text-brick' : 'text-steel'}"
              aria-current={step === "details" ? "step" : undefined}
            >
              <span
                class="flex h-5 w-5 shrink-0 items-center justify-center rounded-stud border-2 text-[0.65rem]
                       {step === 'details'
                  ? 'border-brick bg-brick text-white'
                  : 'border-plate bg-white text-steel'}"
              >
                2
              </span>
              Details
            </li>
          </ol>
        {/if}

        <form onsubmit={submit} class="mt-4 space-y-4 border-t border-plate pt-4">
          {#if !editing && step === "lookup"}
            <!-- Wizard step 1: just identify the set, let the catalog fetch its facts. -->
            <div class="space-y-3">
              <div>
                <label class="label" for="kit-number">Set number</label>
                <input
                  id="kit-number"
                  class="field font-mono text-base"
                  bind:value={setNumber}
                  placeholder="e.g. 10305"
                  autocomplete="off"
                  spellcheck="false"
                  onkeydown={(event) => {
                    if (event.key === "Enter") {
                      event.preventDefault();
                      if (setNumber.trim()) void lookupPanel?.lookup();
                    }
                  }}
                />
              </div>

              {#if catalogReady}
                <CatalogLookup
                  bind:this={lookupPanel}
                  {setNumber}
                  disabled={busy}
                  prominent
                  onapply={applyCatalog}
                  onempty={() => (manualDetails = true)}
                />
              {/if}

              {#if manualDetails || catalogReady === false}
                <button
                  type="button"
                  class="btn-primary w-full"
                  onclick={() => {
                    error = "";
                    step = "details";
                  }}
                >
                  Enter details manually
                </button>
              {/if}

            </div>
          {:else}
            {#if editing}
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
                  <input
                    id="kit-name"
                    class="field"
                    bind:value={name}
                    placeholder="Lion Knights' Castle"
                    required
                  />
                </div>
              </div>

              {#if catalogReady}
                <CatalogLookup
                  {setNumber}
                  disabled={busy}
                  onapply={applyCatalog}
                  onempty={() => (manualDetails = true)}
                />
              {/if}
            {/if}

            <section class="rounded-stud border-2 border-plate bg-white p-3.5">
              {#if !editing}
                <div class="flex flex-wrap items-center justify-between gap-2 border-b border-plate pb-2.5">
                  <p class="text-xs text-steel">
                    Set number
                    <span class="font-mono text-sm font-semibold text-night">{setNumber}</span>
                  </p>
                  <button
                    type="button"
                    class="text-xs font-semibold text-steel underline hover:text-brick"
                    onclick={() => {
                      error = "";
                      step = "lookup";
                    }}
                  >
                    Change
                  </button>
                </div>

                {#if manualDetails && catalogReady !== false}
                  <p
                    class="mt-2.5 rounded-stud border border-condBuilt/30 bg-condBuilt/10 px-2.5 py-1.5 text-xs font-medium text-condBuilt"
                    role="status"
                  >
                    The catalog had no details for that set — enter them manually below.
                  </p>
                {/if}
              {/if}

                {#if detailsLocked}
                  <div class="mt-3">
                    <p class="text-base leading-snug font-semibold text-night">{name}</p>
                    <p class="mt-0.5 text-sm text-steel">
                      {theme || "No theme"}{releaseYear ? ` · ${releaseYear}` : ""}
                    </p>
                  </div>
                  <dl class="mt-3 grid grid-cols-3 gap-3 border-t border-plate pt-3">
                    <div>
                      <dt class="text-xs text-steel">Pieces</dt>
                      <dd class="price mt-0.5 text-sm font-semibold text-night">
                        {pieceCount.trim() ? count(Number(pieceCount)) : "—"}
                      </dd>
                    </div>
                    <div>
                      <dt class="text-xs text-steel">Minifigs</dt>
                      <dd class="price mt-0.5 text-sm font-semibold text-night">
                        {minifigCount.trim() ? count(Number(minifigCount)) : "—"}
                      </dd>
                    </div>
                    <div>
                      <dt class="text-xs text-steel">Retail</dt>
                      <dd class="price mt-0.5 text-sm font-semibold text-night">
                        {retail.trim() ? euro(parseEuroToCents(retail)) : "—"}
                      </dd>
                    </div>
                  </dl>
                {:else}
                  {#if !editing}
                    <div class="mt-3">
                      <label class="label" for="kit-name">Name</label>
                      <input
                        id="kit-name"
                        class="field"
                        bind:value={name}
                        placeholder="Lion Knights' Castle"
                        required
                      />
                    </div>
                  {/if}

                  <div class="mt-3 grid grid-cols-2 gap-3">
                    <div>
                      <label class="label" for="kit-theme">Theme</label>
                      <input
                        id="kit-theme"
                        class="field"
                        bind:value={theme}
                        placeholder="Icons"
                        list="theme-suggestions"
                      />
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

                  <div class="mt-3 grid grid-cols-3 gap-3">
                    <div>
                      <label class="label" for="kit-pieces">Pieces</label>
                      <input
                        id="kit-pieces"
                        class="field"
                        type="number"
                        min="0"
                        bind:value={pieceCount}
                        placeholder="4514"
                      />
                    </div>
                    <div>
                      <label class="label" for="kit-minifigs">Minifigs</label>
                      <input
                        id="kit-minifigs"
                        class="field"
                        type="number"
                        min="0"
                        bind:value={minifigCount}
                        placeholder="22"
                      />
                    </div>
                    <div>
                      <label class="label" for="kit-retail">Retail (€)</label>
                      <input
                        id="kit-retail"
                        class="field"
                        inputmode="decimal"
                        bind:value={retail}
                        placeholder="399.99"
                      />
                    </div>
                  </div>
                {/if}

              <div class="mt-3 border-t border-plate pt-3">
                <label class="label" for="kit-notes">Notes</label>
                <textarea id="kit-notes" class="field resize-none" rows="2" bind:value={notes}></textarea>
              </div>
            </section>

            <!-- Optional, and only on create: editing stops at the kit's facts and
                 the kit page owns the copies. The three fields that matter at
                 registration are visible; the rest stay behind a disclosure so
                 the form does not double in length. -->
            {#if !editing}
              <section class="rounded-stud border-2 border-plate bg-stud/40 p-3.5">
                <label class="flex cursor-pointer items-start gap-3">
                  <input
                    type="checkbox"
                    class="mt-0.5 h-4 w-4 shrink-0 accent-brick"
                    bind:checked={withCopy}
                  />
                  <span class="min-w-0">
                    <span class="block text-sm font-semibold text-night">Add a copy now</span>
                    <span class="block text-xs text-steel">
                      Optional — record condition, quantity and what you paid.
                    </span>
                  </span>
                </label>

                {#if withCopy}
                  <div id="kit-copy-fields" class="mt-3 space-y-3 border-t border-plate pt-3">
                  <div>
                    <span id="kit-copy-condition" class="label">Condition</span>
                    <div class="grid grid-cols-2 gap-2 sm:grid-cols-4" role="group" aria-labelledby="kit-copy-condition">
                      {#each CONDITIONS as option (option)}
                        <button
                          type="button"
                          aria-pressed={copyCondition === option}
                          class="rounded-stud border-2 px-2 py-2 text-xs font-semibold transition
                                 {copyCondition === option
                            ? 'border-brick bg-brick/10 text-brick'
                            : 'border-plate bg-white text-steel hover:border-steel/40'}"
                          onclick={() => (copyCondition = option)}
                        >
                          {option.charAt(0).toUpperCase() + option.slice(1)}
                        </button>
                      {/each}
                    </div>
                  </div>

                  <div class="grid grid-cols-2 gap-3">
                    <div>
                      <label class="label" for="kit-copy-qty">How many</label>
                      <input id="kit-copy-qty" class="field" type="number" min="1" bind:value={copyQuantity} />
                    </div>
                    <div>
                      <label class="label" for="kit-copy-paid">Paid each (€)</label>
                      <input
                        id="kit-copy-paid"
                        class="field"
                        inputmode="decimal"
                        bind:value={copyPaid}
                        placeholder={retail || "299.99"}
                      />
                    </div>
                  </div>

                  <button
                    type="button"
                    class="py-1 text-xs font-semibold text-steel hover:text-brick"
                    aria-expanded={copyDetails}
                    onclick={() => (copyDetails = !copyDetails)}
                  >
                    {copyDetails ? "Fewer details" : "More copy details"}
                  </button>

                  {#if copyDetails}
                    <div class="grid grid-cols-2 gap-3">
                      <div>
                        <label class="label" for="kit-copy-worth">Worth now (€)</label>
                        <input
                          id="kit-copy-worth"
                          class="field"
                          inputmode="decimal"
                          bind:value={copyWorth}
                          placeholder={copyWorthPlaceholder}
                        />
                      </div>
                      <div>
                        <label class="label" for="kit-copy-date">Purchased on</label>
                        <input id="kit-copy-date" class="field" type="date" bind:value={copyPurchased} />
                      </div>
                    </div>
                    <div>
                      <label class="label" for="kit-copy-location">Stored in</label>
                      <input
                        id="kit-copy-location"
                        class="field"
                        bind:value={copyLocation}
                        placeholder="Attic shelf B"
                        autocomplete="off"
                      />
                    </div>
                    <div>
                      <label class="label" for="kit-copy-notes">Copy notes</label>
                      <textarea id="kit-copy-notes" class="field resize-none" rows="2" bind:value={copyNotes}></textarea>
                    </div>
                  {/if}

                  <p class="text-xs text-steel">
                    Leave “paid” blank to use the set's retail price, or enter 0 if you paid nothing. Leave
                    “worth now” blank to use the latest collected market estimate for the chosen
                    condition, else the set's retail price.
                  </p>
                  </div>
                {/if}
              </section>
            {/if}
          {/if}

          {#if error}
            <p class="rounded-stud border-2 border-brick/30 bg-brick/8 px-3 py-2 text-sm font-semibold text-brick" role="alert">
              {error}
            </p>
          {/if}

          <div class="flex flex-wrap items-center justify-end gap-2 border-t border-plate pt-3">
            {#if !editing && step === "details"}
              <button
                type="button"
                class="btn-ghost mr-auto"
                disabled={busy}
                onclick={() => {
                  error = "";
                  step = "lookup";
                }}
              >
                Back
              </button>
            {/if}
            <button type="button" class="btn-ghost" disabled={busy} onclick={onclose}>Cancel</button>
            {#if editing || step === "details"}
              <button
                type="submit"
                class="btn-primary"
                disabled={busy || (detailsLocked && !name.trim())}
              >
                {busy ? "Saving…" : submitLabel}
              </button>
            {/if}
          </div>
        </form>
      </div>
    </div>
  </div>
{/if}
