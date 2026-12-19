<script lang="ts">
  import { fade, scale } from "svelte/transition";
  import { ApiError, api, encodeSetNumber } from "../lib/api";
  import { flash, kits, refresh } from "../lib/stores";
  import { count } from "../lib/format";
  import { CONDITION_LABELS } from "../lib/collection";
  import { CONDITIONS, type CatalogSet, type Condition, type Copy, type Kit } from "../lib/types";
  import {
    IMPORT_LIMIT,
    importCopy,
    planImport,
    plural,
    type ImportEntry,
    type ImportPlan,
    type SkipReason,
  } from "../lib/bulkImport";
  import SetThumb from "./SetThumb.svelte";

  // Registering a collection one kit at a time is the wrong shape for the moment
  // you actually have: you come back from a haul, or you have a wish list, and it
  // is one paste. This takes the numbers, asks the catalog for each set's facts,
  // and gives every one a single copy.
  //
  // The work runs in the client, one set at a time, over the endpoints the rest
  // of the app already uses (`/catalog/set`, `POST /kits`, `POST /copies`). That
  // is deliberate: a batch endpoint would answer once, at the end, and the useful
  // thing here is watching each set land — plus retrying only the ones that did
  // not. No rule is re-implemented; the catalog still decides the facts and the
  // services still validate them.
  let { open = false, onclose }: { open?: boolean; onclose: () => void } = $props();

  type RowState =
    | "looking"
    | "adding"
    | "added"
    | "owned"
    | "notfound"
    | "failed"
    | "copyfailed";

  type Outcome = {
    state: RowState;
    /** The catalog's name, once it is known — the row is unrecognisable without it. */
    name?: string;
    /** Set when the kit exists, so a failed copy can be retried on its own. */
    kitId?: number;
    message?: string;
  };

  let text = $state("");
  let condition = $state<Condition>("complete");
  let running = $state(false);
  let outcomes = $state<Record<string, Outcome>>({});
  let textarea = $state<HTMLTextAreaElement>();

  /**
   * The plan as it was when the run started.
   *
   * Freezing is not cosmetic: the run calls `refresh()` when it finishes, so the
   * kits it just created arrive in `$kits` and would be re-classified as
   * "already yours" — the results list would empty itself at the finish line.
   */
  let snapshot = $state<ImportPlan | null>(null);

  const ownedNumbers = $derived($kits.map((kit) => kit.set_number));
  const plan = $derived(snapshot ?? planImport(text, ownedNumbers));
  const targets = $derived(plan.ready);
  const started = $derived(Object.keys(outcomes).length > 0);

  const FINAL = new Set<RowState>(["added", "owned", "notfound", "failed", "copyfailed"]);

  const done = $derived(
    targets.filter((entry) => {
      const state = outcomes[entry.key]?.state;
      return state !== undefined && FINAL.has(state);
    }).length,
  );
  const allDone = $derived(targets.length > 0 && done === targets.length);
  const pct = $derived(targets.length === 0 ? 0 : Math.round((done / targets.length) * 100));

  /** Rows that ended badly enough to be worth another attempt. */
  const retryable = $derived(
    targets.filter((entry) => {
      const state = outcomes[entry.key]?.state;
      return state === "failed" || state === "notfound" || state === "copyfailed";
    }),
  );

  /** Read by the headline, the toast, and the live region — one wording. */
  function summarise(): string {
    if (targets.length === 0) return "";
    if (!allDone) return `Importing ${count(done)} of ${count(targets.length)}…`;
    let added = 0;
    let owned = 0;
    let missing = 0;
    let failed = 0;
    for (const entry of targets) {
      switch (outcomes[entry.key]?.state) {
        case "added":
          added += 1;
          break;
        case "owned":
          owned += 1;
          break;
        case "notfound":
          missing += 1;
          break;
        case "failed":
        case "copyfailed":
          failed += 1;
          break;
      }
    }
    const parts: string[] = [];
    if (added) parts.push(`${count(added)} ${plural(added, "set", "sets")} added with a copy`);
    if (owned) parts.push(`${count(owned)} already in your collection`);
    if (missing) parts.push(`${count(missing)} not in the catalog`);
    if (failed) parts.push(`${count(failed)} failed`);
    return parts.join(" · ");
  }

  const headline = $derived(summarise());

  // Row tone and status colour are maps, not template strings: Tailwind reads
  // the source text, so a class assembled at runtime would never be generated.
  const ROW_TONE: Record<string, string> = {
    added: "border-condSealed/40 bg-condSealed/5",
    owned: "border-plate bg-stud/60",
    notfound: "border-condBuilt/40 bg-condBuilt/5",
    failed: "border-brick/35 bg-brick/5",
    copyfailed: "border-brick/35 bg-brick/5",
  };

  function rowTone(outcome: Outcome | undefined): string {
    return (outcome && ROW_TONE[outcome.state]) || "border-plate bg-white";
  }

  const SKIP_LABELS: Record<SkipReason, string> = {
    invalid: "not a set number",
    duplicate: "repeated in this list",
    owned: "already in your collection",
    "over-limit": `over the ${IMPORT_LIMIT} limit`,
  };

  const reducedMotion =
    typeof window !== "undefined" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  const panelIn = { duration: reducedMotion ? 0 : 140, start: 0.96, opacity: 0 };
  const backdrop = { duration: reducedMotion ? 0 : 110 };

  // Opening starts a fresh run: a stale list of results from the previous batch
  // would read as if those sets were just imported.
  $effect(() => {
    if (open) {
      text = "";
      outcomes = {};
      condition = "complete";
      textarea?.focus();
    }
  });

  // Editing the list invalidates both the results and the frozen plan, because
  // they describe numbers that are no longer in the box. The textarea is
  // disabled mid-run, so this can only fire on idle edits.
  $effect(() => {
    text;
    snapshot = null;
    outcomes = {};
  });

  function setOutcome(key: string, next: Outcome): void {
    outcomes = { ...outcomes, [key]: next };
  }

  function reason(err: unknown, fallback: string): string {
    return err instanceof ApiError ? err.message : fallback;
  }

  function close(): void {
    // Closing mid-run would unmount the loop's UI while it keeps writing rows
    // and refreshing the collection behind the dialog.
    if (running) return;
    onclose();
  }

  function onKey(event: KeyboardEvent): void {
    if (open && event.key === "Escape") close();
  }

  /** Catalog facts, then the kit, then its one copy. Each step can fail alone. */
  async function importOne(entry: ImportEntry): Promise<void> {
    const key = entry.key;
    setOutcome(key, { state: "looking" });

    let found: CatalogSet;
    try {
      found = await api.get<CatalogSet>(`/catalog/set/${encodeSetNumber(entry.input)}`);
    } catch (err) {
      const missing = err instanceof ApiError && err.code === "set_not_found";
      setOutcome(key, {
        state: missing ? "notfound" : "failed",
        message: missing
          ? "The catalog has no set with that number."
          : reason(err, "The catalog lookup failed."),
      });
      return;
    }

    setOutcome(key, { state: "adding", name: found.kit.name });

    let created: Kit;
    try {
      created = await api.post<Kit>("/kits", found.kit);
    } catch (err) {
      // The server is the authority on duplicates, not the client's snapshot:
      // another tab may have added the set since the page loaded.
      if (err instanceof ApiError && err.code === "duplicate_set_number") {
        setOutcome(key, { state: "owned", name: found.kit.name });
        return;
      }
      setOutcome(key, {
        state: "failed",
        name: found.kit.name,
        message: reason(err, "The set could not be saved."),
      });
      return;
    }

    await addCopy(key, created.id, found.kit.name);
  }

  async function addCopy(key: string, kitId: number, name: string): Promise<void> {
    setOutcome(key, { state: "adding", name, kitId });
    try {
      await api.post<Copy>(`/kits/${kitId}/copies`, importCopy(condition));
      setOutcome(key, { state: "added", name, kitId });
    } catch (err) {
      // The kit survived; saying "failed" would send the user to re-add it and
      // collide with its set number.
      setOutcome(key, {
        state: "copyfailed",
        name,
        kitId,
        message: reason(err, "The copy could not be added."),
      });
    }
  }

  /** Retry one row: a saved kit only needs its copy, everything else starts over. */
  async function retryOne(entry: ImportEntry): Promise<void> {
    const outcome = outcomes[entry.key];
    if (outcome?.state === "copyfailed" && outcome.kitId) {
      await addCopy(entry.key, outcome.kitId, outcome.name ?? entry.input);
      return;
    }
    await importOne(entry);
  }

  async function run(entries: ImportEntry[]): Promise<void> {
    if (running || entries.length === 0) return;
    // Freeze first, so the refresh at the end cannot rewrite the list under the
    // results the user is reading.
    if (!snapshot) snapshot = plan;
    running = true;
    try {
      for (const entry of entries) {
        // Sequential on purpose: each un-cached set is one request to a public
        // page, and the rows are the progress bar. A retried row whose kit
        // already saved only repeats the copy step.
        await retryOne(entry);
      }
    } finally {
      running = false;
      // One refresh for the whole batch: the totals are the backend's answer,
      // and recomputing them per set would be four requests per row.
      await refresh();
      const failed = retryable.length;
      if (targets.length > 0) flash(summarise(), failed > 0 ? "err" : "ok");
    }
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
      aria-label="Close"
      onclick={close}
      disabled={running}
      transition:fade={backdrop}
    ></button>
    <div class="relative flex min-h-full items-start justify-center p-4 sm:items-center">
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="bulk-import-title"
        class="relative my-auto w-full max-w-2xl rounded-stud border-2 border-plate bg-white p-5 shadow-crisp"
        in:scale={panelIn}
        out:fade={backdrop}
      >
        <h2 id="bulk-import-title" class="text-xl">Import sets</h2>
        <p class="mt-0.5 text-sm text-steel">
          Paste set numbers. Each one becomes a kit with one copy — the catalog supplies the name,
          pieces and retail price, so Paid defaults to the set's retail price (or edit a copy to enter 0 or what you paid).
        </p>

        <form
          class="mt-4 space-y-3"
          onsubmit={(event) => {
            event.preventDefault();
            if (!running && !started) run([...targets]);
          }}
        >
          <div>
            <label class="label" for="bulk-numbers">Set numbers</label>
            <textarea
              id="bulk-numbers"
              class="field resize-y font-mono leading-relaxed"
              rows="3"
              bind:this={textarea}
              bind:value={text}
              disabled={running}
              aria-describedby="bulk-summary"
              placeholder="10305, 75192, 10276"
              spellcheck="false"
              autocapitalize="off"
              autocomplete="off"
            ></textarea>

            <p id="bulk-summary" class="mt-1 text-xs text-steel">
              {#if started}
                <span class="font-semibold text-night">{headline}</span>
              {:else if plan.counts.ready > 0}
                <span class="font-semibold text-night">
                  {count(plan.counts.ready)} {plural(plan.counts.ready, "set", "sets")} ready
                </span>
                {#if plan.skipped.length}
                  ·
                {/if}
              {/if}
              {#if !started}
                {#if plan.counts.duplicate}
                  {count(plan.counts.duplicate)} repeated in the list
                {/if}
                {#if plan.counts.duplicate && (plan.counts.owned || plan.counts.invalid || plan.counts.overLimit)}
                  ·
                {/if}
                {#if plan.counts.owned}
                  {count(plan.counts.owned)} already in your collection
                {/if}
                {#if plan.counts.owned && (plan.counts.invalid || plan.counts.overLimit)}
                  ·
                {/if}
                {#if plan.counts.invalid}
                  {count(plan.counts.invalid)} not a set number
                {/if}
                {#if plan.counts.invalid && plan.counts.overLimit}
                  ·
                {/if}
                {#if plan.counts.overLimit}
                  {count(plan.counts.overLimit)} over the {IMPORT_LIMIT} limit
                {/if}
                {#if plan.counts.ready === 0 && plan.skipped.length === 0}
                  Commas, semicolons, spaces or newlines. Sets you already own are skipped.
                {/if}
              {/if}
            </p>

            {#if plan.skipped.length}
              <!-- Every skipped number is named, because a silent drop is how a
                   paste loses a set nobody notices is missing. -->
              <details class="mt-1.5 rounded-stud border border-plate bg-stud/60 px-3 py-2">
                <summary class="cursor-pointer text-xs font-semibold text-steel">
                  {count(plan.skipped.length)}
                  {plural(plan.skipped.length, "number will be skipped", "numbers will be skipped")}
                </summary>
                <ul class="mt-2 flex flex-wrap gap-1.5">
                  {#each plan.skipped.slice(0, 24) as entry, index (index)}
                    <li class="tag border-plate bg-white text-steel">
                      <span class="font-mono">{entry.input}</span>
                      <span class="font-normal">· {SKIP_LABELS[entry.skip]}</span>
                    </li>
                  {/each}
                  {#if plan.skipped.length > 24}
                    <li class="tag border-plate bg-white text-steel">
                      +{count(plan.skipped.length - 24)} more
                    </li>
                  {/if}
                </ul>
              </details>
            {/if}
          </div>

          <div>
            <span id="bulk-condition" class="label">These copies are</span>
            <div
              class="grid grid-cols-2 gap-2 sm:grid-cols-4"
              role="group"
              aria-labelledby="bulk-condition"
            >
              {#each CONDITIONS as option (option)}
                <button
                  type="button"
                  aria-pressed={condition === option}
                  disabled={running || started}
                  class="rounded-stud border-2 px-2 py-2 text-xs font-semibold transition
                         {condition === option
                    ? 'border-brick bg-brick/10 text-brick'
                    : 'border-plate bg-white text-steel hover:border-steel/40'}
                         disabled:opacity-60 disabled:pointer-events-none"
                  onclick={() => (condition = option)}
                >
                  {CONDITION_LABELS[option]}
                </button>
              {/each}
            </div>
            <p class="mt-1 text-xs text-steel">
              One copy each. Paid uses the set's retail price until you enter what you paid; worth uses the latest collected market estimate for the chosen condition, else the set's retail price, until you appraise it.
            </p>
          </div>

          {#if targets.length > 0}
            <div>
              <div class="flex items-baseline justify-between gap-2">
                <span class="section-title">Import list</span>
                {#if started}
                  <span class="price text-xs font-semibold text-steel">
                    {count(done)}/{count(targets.length)}
                  </span>
                {:else}
                  <span class="text-xs text-steel">
                    {count(targets.length)}
                    {plural(targets.length, "set", "sets")}
                  </span>
                {/if}
              </div>

              {#if started}
                <!-- A determinate bar, because the count is real: one row
                     finishes at a time. -->
                <div
                  class="mt-1.5 h-1.5 overflow-hidden rounded-full bg-plate/70"
                  role="progressbar"
                  aria-label="Sets imported"
                  aria-valuemin="0"
                  aria-valuemax={targets.length}
                  aria-valuenow={done}
                >
                  <div
                    class="h-full bg-brick transition-[width] duration-300 motion-reduce:transition-none"
                    style="width: {pct}%"
                  ></div>
                </div>
              {/if}

              <ul class="mt-2 max-h-72 space-y-1.5 overflow-y-auto pr-1" aria-label="Sets in this import">
                {#each targets as entry (entry.key)}
                  {@const outcome = outcomes[entry.key]}
                  <li
                    class="flex items-center gap-3 rounded-stud border-2 px-2 py-1.5 transition
                           {rowTone(outcome)}"
                  >
                    {#if outcome?.name}
                      <!-- Only once the set is known: a picture request for a
                           mistyped number would cache a permanent miss under it. -->
                      <SetThumb setNumber={entry.key} size="row" alt={false} />
                    {:else}
                      <span
                        class="flex h-10 w-10 shrink-0 items-center justify-center rounded-stud border border-plate bg-stud/60 font-mono text-[0.6rem] text-steel"
                        aria-hidden="true"
                      >
                        ?
                      </span>
                    {/if}

                    <span class="min-w-0 flex-1">
                      <span class="flex flex-wrap items-baseline gap-x-2">
                        <span class="font-mono text-xs font-bold text-brick">{entry.input}</span>
                        {#if outcome?.name}
                          <span class="truncate text-sm font-semibold text-night">{outcome.name}</span>
                        {/if}
                      </span>
                      {#if outcome?.message}
                        <span class="block text-xs text-brick">{outcome.message}</span>
                      {/if}
                    </span>

                    <span class="flex shrink-0 items-center">
                      {#if outcome?.state === "looking"}
                        <span class="flex items-center gap-1.5 text-xs font-semibold text-steel">
                          <svg
                            viewBox="0 0 24 24"
                            class="h-3.5 w-3.5 animate-spin motion-reduce:animate-none"
                            fill="none"
                            stroke="currentColor"
                            stroke-width="2.5"
                            aria-hidden="true"
                          >
                            <circle cx="12" cy="12" r="9" stroke-opacity="0.25" />
                            <path d="M21 12a9 9 0 0 0-9-9" stroke-linecap="round" />
                          </svg>
                          Reading catalog
                        </span>
                      {:else if outcome?.state === "adding"}
                        <span class="flex items-center gap-1.5 text-xs font-semibold text-steel">
                          <svg
                            viewBox="0 0 24 24"
                            class="h-3.5 w-3.5 animate-spin motion-reduce:animate-none"
                            fill="none"
                            stroke="currentColor"
                            stroke-width="2.5"
                            aria-hidden="true"
                          >
                            <circle cx="12" cy="12" r="9" stroke-opacity="0.25" />
                            <path d="M21 12a9 9 0 0 0-9-9" stroke-linecap="round" />
                          </svg>
                          Adding
                        </span>
                      {:else if outcome?.state === "added"}
                        <span class="flex items-center gap-1.5 text-xs font-semibold text-condSealed">
                          <svg
                            viewBox="0 0 24 24"
                            class="h-3.5 w-3.5"
                            fill="none"
                            stroke="currentColor"
                            stroke-width="3"
                            aria-hidden="true"
                          >
                            <path d="m5 13 4 4L19 7" stroke-linecap="round" stroke-linejoin="round" />
                          </svg>
                          Added
                        </span>
                      {:else if outcome?.state === "owned"}
                        <span class="text-xs font-semibold text-steel">Already yours</span>
                      {:else if outcome?.state === "notfound"}
                        <span class="flex items-center gap-1.5 text-xs font-semibold text-condBuilt">
                          <svg
                            viewBox="0 0 24 24"
                            class="h-3.5 w-3.5"
                            fill="none"
                            stroke="currentColor"
                            stroke-width="2.5"
                            aria-hidden="true"
                          >
                            <path d="M12 4 3 20h18L12 4Z" stroke-linejoin="round" />
                            <path d="M12 10v4M12 17h.01" stroke-linecap="round" />
                          </svg>
                          Not in the catalog
                        </span>
                      {:else if outcome?.state === "failed" || outcome?.state === "copyfailed"}
                        <span class="flex items-center gap-1.5 text-xs font-semibold text-brick">
                          <svg
                            viewBox="0 0 24 24"
                            class="h-3.5 w-3.5"
                            fill="none"
                            stroke="currentColor"
                            stroke-width="2.5"
                            aria-hidden="true"
                          >
                            <circle cx="12" cy="12" r="9" />
                            <path d="m9 9 6 6M15 9l-6 6" stroke-linecap="round" />
                          </svg>
                          {outcome.state === "copyfailed" ? "Kit saved, copy failed" : "Failed"}
                        </span>
                      {:else}
                        <span class="text-xs font-semibold text-steel">Waiting</span>
                      {/if}

                      {#if !running && (outcome?.state === "failed" || outcome?.state === "notfound" || outcome?.state === "copyfailed")}
                        <button
                          type="button"
                          class="ml-2 text-xs font-semibold text-steel underline hover:text-brick"
                          onclick={() => run([entry])}
                        >
                          Retry
                        </button>
                      {/if}
                    </span>
                  </li>
                {/each}
              </ul>
            </div>
          {/if}

          <!-- The calm announcement: the final tally only. Fifty rows would be
               fifty interruptions if each one spoke. -->
          <p class="sr-only" aria-live="polite">
            {#if allDone}{headline}{/if}
          </p>

          <div class="flex flex-wrap items-center justify-end gap-2 border-t border-plate pt-3">
            {#if !started}
              <button type="button" class="btn-ghost" onclick={close}>Cancel</button>
              <button
                type="submit"
                class="btn-primary"
                disabled={plan.counts.ready === 0}
              >
                Import {count(plan.counts.ready)}
                {plural(plan.counts.ready, "set", "sets")}
              </button>
            {:else if running}
              <p class="mr-auto text-xs text-steel">You can close this once it finishes.</p>
              <button type="button" class="btn-primary" disabled>Importing…</button>
            {:else}
              {#if retryable.length > 0}
                <button type="button" class="btn-ghost" onclick={() => run([...retryable])}>
                  Retry {count(retryable.length)} {plural(retryable.length, "set", "sets")}
                </button>
              {/if}
              <button type="button" class="btn-primary" onclick={close}>Done</button>
            {/if}
          </div>
        </form>
      </div>
    </div>
  </div>
{/if}
