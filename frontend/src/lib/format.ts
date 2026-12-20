/** Money and count formatting.
 *
 * Money lives as integer cents everywhere (database, API, stores). It is
 * formatted only at the edge, and parsed back from user input here — a float
 * anywhere in the middle would lose cents on a large collection.
 */

const money = new Intl.NumberFormat("en-IE", {
  style: "currency",
  currency: "EUR",
  minimumFractionDigits: 2,
  maximumFractionDigits: 2,
});

/** A compact form for big totals (the dashboard's headline numbers). */
const moneyCompact = new Intl.NumberFormat("en-IE", {
  style: "currency",
  currency: "EUR",
  notation: "compact",
  maximumFractionDigits: 1,
});

const counts = new Intl.NumberFormat("en-IE");

/** €1,234.56 from 123456. */
export function euro(cents: number | null | undefined): string {
  if (cents === null || cents === undefined || !Number.isFinite(cents)) return "—";
  return money.format(cents / 100);
}

/**
 * For headline tiles where the exact cents do not fit.
 *
 * Only compacts once the number is actually long: "€12.5" instead of "€12.50"
 * loses a cent of precision for no gain in width, so small amounts keep the
 * exact form and only thousands switch notation.
 */
export function euroCompact(cents: number | null | undefined): string {
  if (cents === null || cents === undefined || !Number.isFinite(cents)) return "—";
  if (Math.abs(cents) < 100_000) return money.format(cents / 100);
  return moneyCompact.format(cents / 100);
}

/** 1,234 from 1234. */
export function count(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) return "—";
  return counts.format(value);
}

/**
 * Parse what a person types into cents.
 *
 * Accepts "12", "12.5", "12,50", "€12.50" and "1 234.56". Returns `null` for
 * anything that is not a usable amount, so the caller can decide between
 * "treat as 0" (a blank price) and "reject" (an edit field).
 */
export function parseEuroToCents(input: string): number | null {
  const cleaned = input
    .replace(/[€\s\u00a0]/g, "")
    // A comma is a decimal separator in most of Europe; a dot likewise. With
    // both present, the LAST one is the decimal point ("1.234,56").
    .replace(/[.,](?=.*[.,])/g, "")
    .replace(",", ".");
  if (cleaned === "") return 0;
  if (!/^-?\d*(\.\d*)?$/.test(cleaned)) return null;
  const value = Number.parseFloat(cleaned);
  if (!Number.isFinite(value)) return null;
  return Math.round(value * 100);
}

/** Cents to the plain decimal string an <input type="number"> wants. */
export function centsToInput(cents: number | null | undefined): string {
  if (cents === null || cents === undefined || !Number.isFinite(cents)) return "";
  return (cents / 100).toFixed(2).replace(/\.00$/, "");
}

/** "2024-05-01T…" or "2024-05-01" to "1 May 2024"; "" for absent. */
export function shortDate(value: string | null | undefined): string {
  if (!value) return "";
  const parsed = new Date(value.length <= 10 ? `${value}T00:00:00` : value);
  if (Number.isNaN(parsed.getTime())) return value;
  return parsed.toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric" });
}

/** Date and local time, for repeated snapshots taken on the same day. */
export function shortDateTime(value: string | null | undefined): string {
  if (!value) return "";
  const parsed = new Date(value);
  if (Number.isNaN(parsed.getTime())) return value;
  return parsed.toLocaleString("en-GB", {
    day: "numeric",
    month: "short",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}
