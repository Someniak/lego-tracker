/** Turning a pasted list of set numbers into something the importer can run.
 *
 * Kept out of the component because the interesting part is not the textarea: it
 * is deciding which of the numbers you pasted will actually become a kit. The
 * normal input is a paste out of a spreadsheet or a wish list, so duplicates,
 * blank cells, mistyped numbers and sets you already own all have to be answered
 * by name rather than silently dropped.
 */
import type { Condition } from "./types";

/**
 * How many sets one paste may import.
 *
 * Every un-cached set spends one catalog request, and they are deliberately
 * sequential (the catalog is a public page, not an API to hammer). Fifty is the
 * most that still finishes in under a minute on a cold cache.
 */
export const IMPORT_LIMIT = 50;

/** Mirrors the backend's rule: alphanumeric plus `-`, at most 32 characters. */
const MAX_LENGTH = 32;
const SHAPE = /^[A-Za-z0-9][A-Za-z0-9-]*$/;
/** Every real set number carries a digit. See `isSetNumber`. */
const HAS_DIGIT = /\d/;

/**
 * Whether a token can be a set number.
 *
 * Stricter than the backend on purpose: the backend answers `alphanumeric and
 * short`, and lets the catalog decide the rest. Here the cost of being wrong is a
 * wasted catalog request, and a pasted sentence ("not sure", "a") otherwise turns
 * into two dead lookups. Requiring a digit makes those a visible "not a set
 * number" instead, and no set in the catalog is digits-free.
 */
function isSetNumber(token: string): boolean {
  return token.length <= MAX_LENGTH && SHAPE.test(token) && HAS_DIGIT.test(token);
}

export type SkipReason = "invalid" | "duplicate" | "owned" | "over-limit";

export type ImportEntry = {
  /** What was pasted, trimmed. Shown back so the user can spot a typo. */
  input: string;
  /**
   * The set's identity for comparisons: lowercased, in the catalog's `-1`
   * variant form. Two entries with the same key are the same box.
   */
  key: string;
  /** Why this entry will not be imported; `""` when it will be. */
  skip: SkipReason | "";
};

/** An entry that will not be imported, with the reason always present. */
export type SkippedEntry = ImportEntry & { skip: SkipReason };

export type ImportPlan = {
  /** Entries that will be imported, in the order they were pasted. */
  ready: ImportEntry[];
  /** Entries that will not, with the reason attached to each. */
  skipped: SkippedEntry[];
  counts: {
    ready: number;
    invalid: number;
    duplicate: number;
    owned: number;
    overLimit: number;
  };
};

/**
 * Split a paste into tokens.
 *
 * Comma-separated is the documented shape, but a spreadsheet column arrives
 * newline-separated and a typed list often arrives space-separated, so all of
 * them, and semicolons, count as separators. A set number never contains a
 * space, so splitting on whitespace loses nothing.
 */
export function splitSetList(text: string): string[] {
  return text
    .split(/[\s,;]+/)
    .map((token) => token.trim())
    .filter((token) => token !== "");
}

/**
 * A set's identity for comparisons.
 *
 * The catalog keys on the variant form (`10305-1`) while a collector types the
 * bare number (`10305`), and both are the same kit — so pasting both, or pasting
 * one for a set you already own, has to compare equal. Anything already
 * containing a dash is left alone: `10305-2` is a different set.
 */
export function setKey(raw: string): string {
  const trimmed = raw.trim().toLowerCase();
  return trimmed.includes("-") ? trimmed : `${trimmed}-1`;
}

/**
 * Classify every token in the paste.
 *
 * `owned` is the set numbers already in the collection. They are skipped before
 * any request is spent, which is the difference between "import my wishlist" and
 * "re-read the catalog to be told I own all of it".
 */
export function planImport(
  text: string,
  owned: Iterable<string>,
  limit = IMPORT_LIMIT,
): ImportPlan {
  const ownedKeys = new Set<string>();
  for (const number of owned) ownedKeys.add(setKey(number));

  const seen = new Set<string>();
  const ready: ImportEntry[] = [];
  const skipped: SkippedEntry[] = [];
  const counts = { ready: 0, invalid: 0, duplicate: 0, owned: 0, overLimit: 0 };

  for (const token of splitSetList(text)) {
    const key = setKey(token);

    // An unusable token has no identity, so it is never a duplicate: saying
    // "duplicate" about something that cannot be a set number would be a lie.
    if (!isSetNumber(token)) {
      skipped.push({ input: token, key, skip: "invalid" });
      counts.invalid += 1;
      continue;
    }
    if (seen.has(key)) {
      skipped.push({ input: token, key, skip: "duplicate" });
      counts.duplicate += 1;
      continue;
    }
    seen.add(key);

    if (ownedKeys.has(key)) {
      skipped.push({ input: token, key, skip: "owned" });
      counts.owned += 1;
      continue;
    }
    if (ready.length >= limit) {
      skipped.push({ input: token, key, skip: "over-limit" });
      counts.overLimit += 1;
      continue;
    }

    ready.push({ input: token, key, skip: "" });
    counts.ready += 1;
  }

  return { ready, skipped, counts };
}

/** The copy every imported set gets: one box, in the chosen condition. */
export function importCopy(condition: Condition) {
  return {
    condition,
    quantity: 1,
    purchase_price_cents: null,
    is_gift: false,
    purchase_date: null,
    value_cents: null,
    storage_location: "",
    notes: "",
  };
}

/** "1 set" / "3 sets", without a plural library for one word. */
export function plural(n: number, one: string, many: string): string {
  return n === 1 ? one : many;
}
