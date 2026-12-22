import { describe, expect, it } from "vitest";
import { centsToInput, euro, euroCompact, parseEuroToCents, shortDate, shortDateTime } from "./format";

describe("euro", () => {
  it("formats integer cents as currency", () => {
    expect(euro(123456)).toContain("1,234.56");
    expect(euro(0)).toContain("0.00");
  });

  it("shows a dash for an unknown amount rather than a fake zero", () => {
    expect(euro(null)).toBe("—");
    expect(euro(undefined)).toBe("—");
  });
});

describe("parseEuroToCents", () => {
  it("reads the shapes people actually type", () => {
    expect(parseEuroToCents("12")).toBe(1200);
    expect(parseEuroToCents("12.5")).toBe(1250);
    expect(parseEuroToCents("12,50")).toBe(1250);
    expect(parseEuroToCents("€ 12.50")).toBe(1250);
    expect(parseEuroToCents("1 234,56")).toBe(123456);
    expect(parseEuroToCents("1.234,56")).toBe(123456);
    expect(parseEuroToCents("1,234.56")).toBe(123456);
  });

  it("treats a blank field as zero, so clearing a price is not an error", () => {
    expect(parseEuroToCents("")).toBe(0);
    expect(parseEuroToCents("   ")).toBe(0);
  });

  it("rounds to whole cents instead of carrying a fraction", () => {
    expect(parseEuroToCents("0.005")).toBe(1);
    expect(parseEuroToCents("19.999")).toBe(2000);
  });

  it("rejects text that is not an amount", () => {
    expect(parseEuroToCents("twelve")).toBeNull();
    expect(parseEuroToCents("12x")).toBeNull();
    expect(parseEuroToCents("--3")).toBeNull();
  });
});

describe("centsToInput", () => {
  it("round-trips through parseEuroToCents", () => {
    for (const cents of [0, 5, 1250, 123456]) {
      expect(parseEuroToCents(centsToInput(cents))).toBe(cents);
    }
  });

  it("omits a pointless .00", () => {
    expect(centsToInput(1200)).toBe("12");
    expect(centsToInput(1250)).toBe("12.50");
    expect(centsToInput(null)).toBe("");
  });
});

describe("euroCompact", () => {
  it("shortens large totals", () => {
    expect(euroCompact(12345600)).toMatch(/K|k/);
  });

  it("keeps small amounts exact", () => {
    expect(euroCompact(1250)).toContain("12.50");
  });
});

describe("shortDate", () => {
  it("renders a date-only value", () => {
    expect(shortDate("2024-05-01")).toBe("1 May 2024");
  });

  it("renders a full timestamp", () => {
    expect(shortDate("2024-05-01T10:30:00Z")).toBe("1 May 2024");
  });

  it("returns an empty string for nothing", () => {
    expect(shortDate(null)).toBe("");
    expect(shortDate(undefined)).toBe("");
  });
});

describe("shortDateTime", () => {
  it("includes the date and time for repeated same-day snapshots", () => {
    const value = shortDateTime("2024-05-01T10:30:00Z");
    expect(value).toContain("1 May 2024");
    expect(value).toMatch(/\d{2}:\d{2}/);
    expect(shortDateTime(null)).toBe("");
  });
});
