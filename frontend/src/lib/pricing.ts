/**
 * Pure helpers for the pricing screen.
 *
 * Kept out of the component so the rules that need thought — which way a delta
 * points, what "no price" reads as, how the totals line is worded — are testable
 * without a DOM. Money stays integer cents throughout; formatting happens in the
 * component, at the edge.
 */
import { count, euro } from "./format";
import type {
  PriceHistoryPoint,
  PriceRow,
  PriceTotals,
  RefusedSource,
  RescanReport,
  RescanStatus,
  SourceValue,
} from "./types";

/**
 * The window used for the kit page's typical price: median of the latest
 * daily closes inside the most recent `TYPICAL_WINDOW_DAYS` calendar days,
 * anchored to the newest snapshot rather than wall-clock time so old cached
 * kits still show a value.
 */
export const TYPICAL_WINDOW_DAYS = 3;

export type TypicalCondition = {
  cents: number | null;
  /** Distinct source labels behind the daily closes used for this median. */
  sources: string[];
  /** Number of days that had a known value for this condition. */
  sampleDays: number;
};

export type TypicalPrices = {
  new: TypicalCondition;
  used: TypicalCondition;
  /** Number of calendar days covered, including the latest snapshot day. */
  windowDays: number;
  /** Newest snapshot time, or null when there is no history. */
  latestAt: string | null;
  /** Snapshots inside the window. */
  snapshots: number;
};

function dayKey(timestamp: string): string | null {
  const ms = Date.parse(timestamp);
  return Number.isFinite(ms) ? new Date(ms).toISOString().slice(0, 10) : null;
}

function median(values: number[]): number | null {
  if (values.length === 0) return null;
  const sorted = [...values].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  if (sorted.length % 2 === 1) return sorted[mid];
  return Math.round((sorted[mid - 1] + sorted[mid]) / 2);
}

function sourceLabels(values: SourceValue[]): string[] {
  const names: string[] = [];
  for (const value of values) {
    const name = labelFor(value.source, value.label);
    if (name && !names.includes(name)) names.push(name);
  }
  return names;
}

/**
 * Typical New/Used prices: collapse snapshots to one daily close per
 * condition (the newest known value that day), then take the median over the
 * latest `windowDays` calendar days. Repeated rescans on one day therefore do
 * not weight that day more, and one outlier day does not set the headline.
 */
export function typicalPrices(
  points: PriceHistoryPoint[],
  windowDays = TYPICAL_WINDOW_DAYS,
): TypicalPrices {
  const dated = points
    .map((point) => ({ point, ms: Date.parse(point.fetched_at), day: dayKey(point.fetched_at) }))
    .filter((entry): entry is { point: PriceHistoryPoint; ms: number; day: string } =>
      Number.isFinite(entry.ms) && entry.day !== null,
    )
    .sort((a, b) => b.ms - a.ms);

  if (dated.length === 0) {
    return {
      new: { cents: null, sources: [], sampleDays: 0 },
      used: { cents: null, sources: [], sampleDays: 0 },
      windowDays,
      latestAt: null,
      snapshots: 0,
    };
  }

  const latestDay = dated[0].day;
  const cutoff = new Date(Date.parse(`${latestDay}T00:00:00Z`) - (windowDays - 1) * 86_400_000)
    .toISOString()
    .slice(0, 10);
  const inWindow = dated.filter((entry) => entry.day >= cutoff);

  const condition = (
    valueOf: (point: PriceHistoryPoint) => number | null,
    sourcesOf: (point: PriceHistoryPoint) => SourceValue[],
  ): TypicalCondition => {
    const daily = new Map<string, { cents: number; sources: string[] }>();
    for (const entry of inWindow) {
      if (daily.has(entry.day)) continue;
      const cents = valueOf(entry.point);
      if (cents === null) continue;
      daily.set(entry.day, {
        cents,
        sources: sourceLabels(sourcesOf(entry.point)),
      });
    }
    const closes = [...daily.values()];
    const sources: string[] = [];
    for (const close of closes) {
      for (const source of close.sources) {
        if (!sources.includes(source)) sources.push(source);
      }
    }
    return {
      cents: median(closes.map((close) => close.cents)),
      sources,
      sampleDays: closes.length,
    };
  };

  return {
    new: condition(
      (point) => point.unopened_cents,
      (point) => point.sealed_sources,
    ),
    used: condition(
      (point) => point.opened_cents,
      (point) => point.opened_sources,
    ),
    windowDays,
    latestAt: dated[0].point.fetched_at,
    snapshots: inWindow.length,
  };
}

/**
 * How a source is named on screen.
 *
 * A row's provenance is per-row and per-condition, and providers identify
 * themselves dynamically. The provider-supplied label travels with each value;
 * raw ids are only a fallback for older cached payloads.
 */
export function labelFor(source: string, label?: string): string {
  return label?.trim() || source;
}

/**
 * The sources behind one figure, as a readable list.
 *
 * `"Brickset and BrickOwl"` — the mean is only honest if the screen says whose
 * figures went into it.
 */
export function sourceList(values: SourceValue[]): string {
  const names = values.map((v) => labelFor(v.source, v.label));
  if (names.length === 0) return "";
  if (names.length === 1) return names[0];
  return `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
}

/**
 * The workings behind a mean: `"Brickset €359.00 · BrickOwl €451.83"`.
 *
 * A mean with no workings is a number from nowhere. This is what makes the
 * headline auditable, and it is `""` for a single source (there is nothing to
 * average, so the source name alone explains it).
 */
export function meanWorkings(values: SourceValue[]): string {
  if (values.length < 2) return "";
  return values
    .map((v) => `${labelFor(v.source, v.label)} ${euro(v.cents)}`)
    .join(" · ");
}

/**
 * A signed whole percentage with its sign.
 *
 * `null` renders as `""` rather than `0%`, because "no comparison" and
 * "unchanged" are different claims.
 */
export function signedPct(pct: number | null): string {
  if (pct === null) return "";
  if (pct > 0) return `+${pct}%`;
  return `${pct}%`;
}

/**
 * How far one condition has moved from introduction, as one line.
 *
 * `"down €75.98 (9.5%)"` — the word carries the direction so colour is never the
 * only cue, and the amount is always absolute because the word already has it.
 */
export function gainLine(gainCents: number, gainPct: number | null): string {
  const direction = gainCents > 0 ? "up" : gainCents < 0 ? "down" : "level";
  const pct = signedPct(gainPct);
  const amount = euro(Math.abs(gainCents));
  return pct ? `${direction} ${amount} (${pct})` : `${direction} ${amount}`;
}

/**
 * What a full rescan actually achieved, in one sentence.
 *
 * Three different outcomes are kept apart on purpose: a set that came back
 * priced, a set that was read but had no figure, and a set whose page could not
 * be read. Collapsing them into "rescanned N sets" is how a screen claims a
 * total that its rows do not support.
 */
export function rescanSummary(report: RescanReport): string {
  const plural = report.total === 1 ? "set" : "sets";
  const parts = [`Rescanned ${report.refreshed} of ${report.total} ${plural}`];
  if (report.unpriced > 0) parts.push(`${report.unpriced} had no price`);
  if (report.failed.length > 0) parts.push(`${report.failed.length} failed`);
  return `${parts.join(" · ")}.`;
}

/** A determinate percentage for the live scan bar, or null while preparing. */
export function scanProgressPct(status: RescanStatus | null): number | null {
  if (!status || !status.running || status.total <= 0) return null;
  return Math.min(100, Math.max(0, Math.round((status.completed / status.total) * 100)));
}

/** One live-status line for the price update, naming the current set when known. */
export function scanStatusLabel(status: RescanStatus | null): string {
  if (!status || !status.running) return "Preparing price update…";
  if (status.total <= 0) return "Preparing price update…";
  const base = `Scanning ${count(status.completed)} of ${count(status.total)} sets`;
  const active = status.active_sets?.length ?? 0;
  if (active > 1) return `${base} · ${active} in flight`;
  if (active === 0 && status.current_set) return `${base} · ${status.current_set}`;
  return base;
}

/**
 * A source that refused, spelled out with its set count.
 *
 * It is named rather than hidden because a refusal silently thins the mean: the
 * headline is then an average of fewer figures than the screen's source list
 * implies, and the collector can only know that if this line is here.
 */
export function refusedLine(refused: RefusedSource[]): string {
  if (refused.length === 0) return "";
  return refused
    .map(
      (entry) =>
        `${entry.label} refused ${entry.sets} set${entry.sets === 1 ? "" : "s"}`,
    )
    .join("; ");
}

/**
 * The difference between a set's introduction price and its market price.
 *
 * `null` when either side is unknown. That matters: a set nobody has looked up
 * must read as "no comparison", never as "0 gain", because a zero would be a
 * claim that the set held its value exactly.
 */
export function priceDelta(intro: number | null, market: number | null): number | null {
  if (intro === null || market === null) return null;
  return market - intro;
}

/**
 * The signed percentage move from introduction to market, rounded.
 *
 * `null` when there is nothing honest to divide by: no introduction price, or a
 * zero one (a promo has no RRP, and x/0 is not "infinity percent").
 */
export function priceDeltaPct(intro: number | null, market: number | null): number | null {
  if (intro === null || market === null || intro <= 0) return null;
  return Math.round(((market - intro) / intro) * 100);
}

/** How a delta should read: colour plus the word, so colour is not the only cue. */
export function deltaTone(delta: number | null): "up" | "down" | "flat" | "none" {
  if (delta === null) return "none";
  if (delta > 0) return "up";
  if (delta < 0) return "down";
  return "flat";
}

/**
 * Tailwind classes for a delta. Written as a map rather than a template string
 * because Tailwind scans source text for class names — a class built at runtime
 * would never be generated.
 */
export const DELTA_CLASSES: Record<"up" | "down" | "flat" | "none", string> = {
  up: "text-condSealed",
  down: "text-brick",
  flat: "text-steel",
  none: "text-steel/60",
};

/**
 * The sets whose price a rescan would actually change.
 *
 * A set with no cached page is worth fetching — that is a first price. A stale or
 * missing market figure on a cached page is worth fetching again. A fresh quote
 * is not, and re-requesting it would be the rudeness the cache exists to avoid.
 */
export function needsRescan(rows: PriceRow[]): PriceRow[] {
  return rows.filter((row) => !row.has_price || row.is_stale);
}

/** The oldest quote in the table, which is what the screen's "as of" line means. */
export function oldestQuote(rows: PriceRow[]): string | null {
  let oldest: string | null = null;
  let oldestAt = Number.POSITIVE_INFINITY;
  for (const row of rows) {
    if (!row.fetched_at) continue;
    const at = Date.parse(row.fetched_at);
    if (Number.isNaN(at)) continue;
    if (at < oldestAt) {
      oldestAt = at;
      oldest = row.fetched_at;
    }
  }
  return oldest;
}

/**
 * Sort the table. Rows with no price go last regardless of the key: they are the
 * ones that need action, and burying them under a euro column is how a
 * "why is my estimate low" question gets asked.
 */
export function sortPrices(rows: PriceRow[], sort: "set" | "unopened" | "opened" | "gain"): PriceRow[] {
  const collator = new Intl.Collator("en", { numeric: true, sensitivity: "base" });
  const out = [...rows];
  const valueOf = (row: PriceRow): number | null => {
    switch (sort) {
      case "opened":
        return row.opened_cents;
      case "gain":
        return priceDelta(row.intro_cents, row.unopened_cents);
      default:
        return row.unopened_cents;
    }
  };

  out.sort((a, b) => {
    if (sort === "set") return collator.compare(a.set_number, b.set_number);
    const av = valueOf(a);
    const bv = valueOf(b);
    // Unknown last, in both directions.
    if (av === null && bv === null) return collator.compare(a.set_number, b.set_number);
    if (av === null) return 1;
    if (bv === null) return -1;
    return bv - av || collator.compare(a.set_number, b.set_number);
  });
  return out;
}

/** Search over the fields a collector actually types. */
export function filterPrices(rows: PriceRow[], search: string): PriceRow[] {
  const needle = search.trim().toLowerCase();
  if (!needle) return rows;
  return rows.filter(
    (row) =>
      row.name.toLowerCase().includes(needle) ||
      row.set_number.toLowerCase().includes(needle) ||
      row.theme.toLowerCase().includes(needle),
  );
}

/**
 * A one-line summary of the estimate, and whether it is complete.
 *
 * The point of returning the counts alongside the sentence is that a partial
 * estimate must say it is partial. "€4,120" over eight of eleven sets is a
 * different claim from the same number over all eleven.
 */
export function estimateCaption(totals: PriceTotals): {
  partial: boolean;
  unpriced: number;
  text: string;
} {
  const unpriced = Math.max(0, totals.sets - totals.sets_priced);
  const partial = unpriced > 0;
  if (totals.sets === 0) {
    return { partial: false, unpriced: 0, text: "No sets in the collection yet." };
  }
  if (totals.copies === 0) {
    return {
      partial,
      unpriced,
      text: "No boxes owned, so there is nothing to value yet.",
    };
  }
  const text = partial
    ? `Prices known for ${totals.sets_priced} of ${totals.sets} sets — the rest are not counted.`
    : `Prices known for all ${totals.sets} sets.`;
  return { partial, unpriced, text };
}
