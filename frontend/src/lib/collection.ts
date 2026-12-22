/** Pure helpers over the collection. Kept out of components so they are
 * testable without a DOM and so the same rule is not written twice.
 */
import { euro, shortDate } from "./format";
import type { Condition, Copy, Kit } from "./types";

/** Human labels for the condition enum; the wire value never reaches the UI. */
export const CONDITION_LABELS: Record<Condition, string> = {
  sealed: "Sealed",
  complete: "Complete",
  built: "Built",
  incomplete: "Incomplete",
};

/**
 * Tailwind classes for a condition chip. Written as a map rather than a template
 * string because Tailwind scans source text for class names — a class built at
 * runtime ("bg-cond" + kind) would never be generated.
 */
export const CONDITION_CLASSES: Record<string, string> = {
  sealed: "bg-condSealed/12 text-condSealed border-condSealed/35",
  complete: "bg-condComplete/12 text-condComplete border-condComplete/35",
  built: "bg-condBuilt/12 text-condBuilt border-condBuilt/35",
  incomplete: "bg-condIncomplete/12 text-condIncomplete border-condIncomplete/35",
};

export function conditionLabel(condition: string): string {
  return CONDITION_LABELS[condition as Condition] ?? "Not owned";
}

export function conditionClasses(condition: string): string {
  return CONDITION_CLASSES[condition] ?? "bg-plate/40 text-steel border-plate";
}

/** What the user paid versus what it is worth, as a signed difference. */
export function gain(cents: number, spent: number): number {
  return cents - spent;
}

export type ValueChange = {
  deltaCents: number;
  /** Signed whole percent against Paid; null when Paid is zero or unknown. */
  pct: number | null;
  tone: "up" | "down" | "flat";
};

/** How a kit's total value has moved against what its live sets cost (Paid). */
export function ownedValueChange(
  kit: Pick<Kit, "owned_value_cents" | "spent_cents" | "paid_known">,
): ValueChange | null {
  if (!kit.paid_known || kit.owned_value_cents <= 0) return null;
  const deltaCents = kit.owned_value_cents - kit.spent_cents;
  const tone = deltaCents > 0 ? "up" : deltaCents < 0 ? "down" : "flat";
  const pct = kit.spent_cents > 0 ? Math.round((deltaCents / kit.spent_cents) * 100) : null;
  return { deltaCents, pct, tone };
}

/** One line saying where a copy's current worth came from, never pretending an
 * unknown value is €0.00. */
export function copyValueCaption(
  copy: Pick<
    Copy,
    "value_source" | "value_cents" | "effective_value_cents" | "value_fetched_at" | "value_is_stale"
  >,
): string {
  switch (copy.value_source) {
    case "manual":
      return `Valued at ${euro(copy.value_cents ?? 0)} each by you`;
    case "market": {
      const parts = [`Market estimate ${euro(copy.effective_value_cents ?? 0)} each`];
      if (copy.value_fetched_at) parts.push(`as of ${shortDate(copy.value_fetched_at)}`);
      if (copy.value_is_stale) parts.push("stale");
      return parts.join(" · ");
    }
    case "retail":
      return `Valued at retail (${euro(copy.effective_value_cents ?? 0)} each)`;
    default:
      return "Not valued yet — no market data";
  }
}

/**
 * Filter and sort the kit list in the client.
 *
 * The backend supports both, but the collection screen holds the whole list
 * anyway and filtering locally keeps typing instant — no debounce, no request
 * per keystroke. The server-side query exists for the API's own sake.
 */
export function filterKits(
  list: Kit[],
  opts: { search?: string; theme?: string; sort?: string },
): Kit[] {
  const search = (opts.search ?? "").trim().toLowerCase();
  const theme = (opts.theme ?? "").trim();

  let out = list.filter((kit) => {
    if (theme && kit.theme !== theme) return false;
    if (!search) return true;
    return (
      kit.name.toLowerCase().includes(search) ||
      kit.set_number.toLowerCase().includes(search) ||
      kit.theme.toLowerCase().includes(search)
    );
  });

  const collator = new Intl.Collator("en", { numeric: true, sensitivity: "base" });
  out = [...out];
  switch (opts.sort) {
    case "pieces":
      // Biggest sets you actually own first; then by the set's own size so an
      // unowned wish-list entry still sorts sensibly.
      out.sort(
        (a, b) => b.owned_pieces - a.owned_pieces || b.piece_count - a.piece_count || collator.compare(a.name, b.name),
      );
      break;
    case "value":
      out.sort((a, b) => b.owned_value_cents - a.owned_value_cents || collator.compare(a.name, b.name));
      break;
    case "recent":
      out.sort((a, b) => b.created_at.localeCompare(a.created_at) || b.id - a.id);
      break;
    case "name":
      out.sort((a, b) => collator.compare(a.name, b.name));
      break;
    default:
      // Set number, numerically: "75192" before "10305" is what a collector
      // expects, and a string compare would put "10305" first.
      out.sort((a, b) => collator.compare(a.set_number, b.set_number));
  }
  return out;
}

/** Copies belonging to one kit, live ones first, sold ones after. */
export function copiesForKit(list: Copy[], kitId: number): Copy[] {
  return list
    .filter((copy) => copy.kit_id === kitId)
    .sort((a, b) => Number(a.is_sold) - Number(b.is_sold) || b.id - a.id);
}

/**
 * The share of the collection's worth each theme holds, as a 0–100 number.
 * Guards the empty collection: a divide by zero here would render `NaN%`.
 */
export function themeShares(themes: { theme: string; value_cents: number }[], total: number): number[] {
  if (total <= 0) return themes.map(() => 0);
  return themes.map((t) => Math.round((t.value_cents / total) * 100));
}

/** Every distinct storage location in use, for the datalist suggestions. */
export function storageLocations(kits: Kit[], copies: Copy[]): string[] {
  const set = new Set(copies.map((c) => c.storage_location.trim()).filter(Boolean));
  for (const kit of kits) {
    if (kit.notes.startsWith("location:")) set.add(kit.notes.slice("location:".length).trim());
  }
  return [...set].sort((a, b) => a.localeCompare(b));
}
