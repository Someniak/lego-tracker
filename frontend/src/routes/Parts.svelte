<script lang="ts">
  import { ApiError, api, partImagePath } from "../lib/api";
  import { flash, parts, refresh, stats } from "../lib/stores";
  import { count, euro } from "../lib/format";
  import PartFormModal from "../components/PartFormModal.svelte";
  import ConfirmModal from "../components/ConfirmModal.svelte";

  // The bulk inventory: loose pieces counted by the row, not catalogued piece by
  // piece. This is where "300 of Brick 2x4 in grey" lives.
  let search = $state("");
  let category = $state("");
  let formOpen = $state(false);
  let editing = $state<null | (typeof $parts)[number]>(null);
  let busyId = $state<number | null>(null);
  // Rows whose picture is known to be absent. Many parts have no render, and a
  // broken-image icon on every one of them would be noise, so a miss is
  // remembered per row and the placeholder is drawn instead.
  let noImage = $state<Record<number, true>>({});

  let pending = $state<{
    title: string;
    subtitle: string;
    message: string;
    confirmLabel: string;
    run: () => Promise<void>;
  } | null>(null);
  let busy = $state(false);

  const categories = $derived(
    [...new Set($parts.map((p) => p.category.trim()).filter(Boolean))].sort((a, b) => a.localeCompare(b)),
  );

  const visible = $derived.by(() => {
    const term = search.trim().toLowerCase();
    return $parts.filter((part) => {
      if (category && part.category !== category) return false;
      if (!term) return true;
      return (
        part.name.toLowerCase().includes(term) ||
        part.color.toLowerCase().includes(term) ||
        part.part_number.toLowerCase().includes(term)
      );
    });
  });

  const totals = $derived({
    rows: visible.length,
    quantity: visible.reduce((sum, p) => sum + p.quantity, 0),
    value: visible.reduce((sum, p) => sum + p.total_value_cents, 0),
  });

  /** The +/- stepper. Optimistic-free: the server clamps at zero, so the returned
   * row is what the UI shows rather than a locally guessed number. */
  async function adjust(id: number, delta: number) {
    if (busyId !== null) return;
    busyId = id;
    try {
      const updated = await api.patch<{ quantity: number }>(`/parts/${id}/adjust`, { delta });
      // Patch in place: a full refresh would re-order the list under the user's
      // finger while they are tapping +/- repeatedly.
      parts.update((list) =>
        list.map((part) =>
          part.id === id
            ? { ...part, quantity: updated.quantity, total_value_cents: updated.quantity * part.unit_value_cents }
            : part,
        ),
      );
      // The dashboard totals do come from the server, so keep them honest.
      const fresh = await api.get<typeof $stats>("/stats");
      stats.set(fresh);
    } catch (err) {
      flash(err instanceof ApiError ? err.message : "Could not adjust that row.", "err");
    } finally {
      busyId = null;
    }
  }

  async function runPending() {
    if (!pending) return;
    busy = true;
    try {
      await pending.run();
    } catch (err) {
      flash(err instanceof ApiError ? err.message : "Something went wrong.", "err");
    } finally {
      busy = false;
      pending = null;
    }
  }

  function askDelete(part: { id: number; name: string; color: string; quantity: number }) {
    const partId = part.id;
    pending = {
      title: "Remove these pieces?",
      subtitle: `${count(part.quantity)} × ${part.name}${part.color ? ` (${part.color})` : ""}`,
      message: "The row leaves your loose-part inventory and its worth.",
      confirmLabel: "Remove",
      run: async () => {
        await api.del(`/parts/${partId}`);
        await refresh();
        flash("Pieces removed.");
      },
    };
  }
</script>

<div class="flex flex-wrap items-end justify-between gap-3">
  <div>
    <h1 class="text-3xl text-brick">Loose parts</h1>
    <p class="mt-0.5 text-sm text-steel">
      {#if $parts.length === 0}
        Bulk pieces that are not part of a kit.
      {:else}
        {count($stats?.part_pieces ?? 0)} pieces in {count($parts.length)} rows ·
        {euro($stats?.parts_value_cents ?? 0)}
      {/if}
    </p>
  </div>
  <button
    class="btn-primary"
    onclick={() => {
      editing = null;
      formOpen = true;
    }}
  >
    <svg viewBox="0 0 24 24" class="h-4 w-4" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true">
      <path d="M12 5v14M5 12h14" stroke-linecap="round" />
    </svg>
    Add pieces
  </button>
</div>

<div class="mt-4 flex flex-wrap items-center gap-2">
  <div class="relative min-w-[12rem] flex-1">
    <label class="sr-only" for="part-search">Search loose parts</label>
    <input
      id="part-search"
      type="search"
      class="field pl-9"
      bind:value={search}
      placeholder="Search by part, colour or part number…"
      autocomplete="off"
    />
    <svg
      viewBox="0 0 24 24"
      class="pointer-events-none absolute top-1/2 left-3 h-4 w-4 -translate-y-1/2 text-steel"
      fill="none"
      stroke="currentColor"
      stroke-width="2"
      aria-hidden="true"
    >
      <circle cx="11" cy="11" r="7" />
      <path d="m16 16 4.5 4.5" stroke-linecap="round" />
    </svg>
  </div>

  {#if categories.length > 1}
    <label class="sr-only" for="part-category">Filter by category</label>
    <select id="part-category" class="field w-auto" bind:value={category}>
      <option value="">All categories</option>
      {#each categories as option (option)}
        <option value={option}>{option}</option>
      {/each}
    </select>
  {/if}
</div>

{#if $parts.length === 0}
  <div class="card mt-5 text-center">
    <h2 class="text-lg">No loose parts yet</h2>
    <p class="mx-auto mt-1 max-w-md text-sm text-steel">
      A row is one kind of piece in one colour: “Brick 2x4, Light Bluish Gray, 300 of them,
      worth 3c each”. Add the piles you actually dig through.
    </p>
    <button
      class="btn-primary mt-4"
      onclick={() => {
        editing = null;
        formOpen = true;
      }}
    >
      Add your first row
    </button>
  </div>
{:else if visible.length === 0}
  <div class="card mt-5 text-center">
    <p class="text-sm text-steel">No row matches that search.</p>
    <button
      class="btn-ghost mt-3"
      onclick={() => {
        search = "";
        category = "";
      }}
    >
      Clear filters
    </button>
  </div>
{:else}
  <div class="mt-5 overflow-hidden rounded-stud border-2 border-plate bg-white shadow-crisp">
    <!-- Header row: hidden on a phone, where each row stacks instead of scrolling
         a table sideways. -->
    <div class="hidden grid-cols-[1fr_7rem_6rem_7rem_5.5rem] gap-3 border-b-2 border-plate bg-stud px-4 py-2 lg:grid">
      <span class="section-title">Piece</span>
      <span class="section-title text-right">Quantity</span>
      <span class="section-title text-right">Each</span>
      <span class="section-title text-right">Worth</span>
      <span class="section-title text-right">Actions</span>
    </div>

    <ul class="divide-y divide-plate">
      {#each visible as part (part.id)}
        <li class="grid gap-2 px-4 py-3 lg:grid-cols-[1fr_7rem_6rem_7rem_5.5rem] lg:items-center lg:gap-3">
          <div class="flex min-w-0 items-center gap-2.5">
            <!-- The picture is the point: a collector recognises a piece by
                 sight. Served from our own origin, from the bytes we stored. -->
            {#if part.part_number && !noImage[part.id]}
              <img
                src={partImagePath(part.part_number, part.color)}
                alt=""
                class="h-10 w-10 shrink-0 rounded-stud border border-plate bg-white object-contain"
                loading="lazy"
                onerror={() => (noImage[part.id] = true)}
              />
            {:else}
              <span
                class="flex h-10 w-10 shrink-0 items-center justify-center rounded-stud border border-plate bg-stud/60 text-plate"
                aria-hidden="true"
              >
                <svg viewBox="0 0 24 24" class="h-5 w-5" fill="currentColor">
                  <rect x="2" y="9" width="20" height="12" rx="1" />
                  <rect x="5" y="4" width="5" height="5" rx="1" />
                  <rect x="14" y="4" width="5" height="5" rx="1" />
                </svg>
              </span>
            {/if}
            <div class="min-w-0">
              <p class="truncate text-sm font-semibold text-night" title={part.name}>{part.name}</p>
              <p class="truncate text-xs text-steel">
                {part.color || "No colour"}{part.category ? ` · ${part.category}` : ""}{part.part_number
                  ? ` · #${part.part_number}`
                  : ""}{part.storage_location
                  ? ` · in ${part.storage_location}`
                  : ""}
              </p>
            </div>
          </div>

          <!-- The stepper: the most-used control on this screen, so it gets the
               largest hit area. -->
          <div class="flex items-center gap-1 lg:justify-end">
            <button
              class="icon-btn h-9 min-h-9 w-9 min-w-9 text-base"
              aria-label="One fewer"
              disabled={busyId === part.id || part.quantity === 0}
              onclick={() => adjust(part.id, -1)}
            >
              −
            </button>
            <span class="price min-w-[3rem] text-center text-sm font-bold text-night" aria-live="polite">
              {count(part.quantity)}
            </span>
            <button
              class="icon-btn h-9 min-h-9 w-9 min-w-9 text-base"
              aria-label="One more"
              disabled={busyId === part.id}
              onclick={() => adjust(part.id, 1)}
            >
              +
            </button>
          </div>

          <p class="text-xs text-steel lg:text-right">
            <span class="lg:hidden">Each: </span><span class="price">{euro(part.unit_value_cents)}</span>
          </p>
          <p class="price text-sm font-semibold text-night lg:text-right">
            <span class="text-xs font-normal text-steel lg:hidden">Worth: </span>{euro(part.total_value_cents)}
          </p>

          <div class="flex gap-1 lg:justify-end">
            <button
              class="rounded-stud px-2 py-1 text-xs font-semibold text-steel hover:bg-plate/40 hover:text-night"
              onclick={() => {
                editing = part;
                formOpen = true;
              }}
            >
              Edit
            </button>
            <button
              class="rounded-stud px-2 py-1 text-xs font-semibold text-brick hover:bg-brick/10"
              onclick={() => askDelete(part)}
            >
              Remove
            </button>
          </div>
        </li>
      {/each}
    </ul>

    <div class="flex flex-wrap justify-end gap-x-5 gap-y-1 border-t-2 border-plate bg-stud px-4 py-2 text-xs font-semibold text-steel">
      <span>{count(totals.rows)} rows</span>
      <span>{count(totals.quantity)} pieces</span>
      <span class="text-night">Worth {euro(totals.value)}</span>
    </div>
  </div>
{/if}

<PartFormModal open={formOpen} part={editing} onclose={() => (formOpen = false)} />

<ConfirmModal
  open={!!pending}
  danger={false}
  title={pending?.title ?? ""}
  subtitle={pending?.subtitle ?? ""}
  message={pending?.message ?? ""}
  confirmLabel={busy ? "Working…" : (pending?.confirmLabel ?? "")}
  cancelLabel="Cancel"
  {busy}
  onconfirm={runPending}
  oncancel={() => (pending = null)}
/>
