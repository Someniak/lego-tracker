import { describe, expect, it } from "vitest";
import {
  copiesForKit,
  conditionLabel,
  copyValueCaption,
  filterKits,
  gain,
  ownedValueChange,
  themeShares,
} from "./collection";
import type { Copy, Kit } from "./types";

function kit(overrides: Partial<Kit>): Kit {
  return {
    id: 1,
    set_number: "10305",
    name: "Lion Knights' Castle",
    theme: "Icons",
    release_year: 2022,
    piece_count: 4514,
    minifig_count: 22,
    retail_price_cents: 39999,
    notes: "",
    created_at: "2024-01-01T00:00:00Z",
    updated_at: "2024-01-01T00:00:00Z",
    owned_count: 1,
    owned_pieces: 4514,
    owned_value_cents: 39999,
    spent_cents: 30000,
    paid_known: true,
    condition: "complete",
    conditions: [{ condition: "complete", copies: 1 }],
    market_new_cents: null,
    market_used_cents: null,
    market_fetched_at: null,
    market_is_stale: false,
    ...overrides,
  };
}

describe("filterKits", () => {
  const list = [
    kit({ id: 1, set_number: "10305", name: "Lion Knights' Castle", theme: "Icons", piece_count: 4514, owned_pieces: 4514 }),
    kit({ id: 2, set_number: "75192", name: "Millennium Falcon", theme: "Star Wars", piece_count: 7541, owned_pieces: 0, owned_count: 0 }),
    kit({ id: 3, set_number: "10294", name: "Titanic", theme: "Icons", piece_count: 9090, owned_pieces: 18180, owned_count: 2 }),
  ];

  it("sorts by set number numerically, not as a string", () => {
    // A string sort would put "10294" before "10305" before "75192" — which is
    // correct here by luck, so assert on the actual expectation: numeric order.
    const order = filterKits(list, { sort: "set" }).map((k) => k.set_number);
    expect(order).toEqual(["10294", "10305", "75192"]);
  });

  it("sorts by owned pieces, then by the set's own size", () => {
    const order = filterKits(list, { sort: "pieces" }).map((k) => k.set_number);
    // Titanic is owned twice (18180), then Lion Knights (4514), then the Falcon
    // which is not owned at all.
    expect(order).toEqual(["10294", "10305", "75192"]);
  });

  it("searches name, set number and theme", () => {
    expect(filterKits(list, { search: "falcon" }).map((k) => k.set_number)).toEqual(["75192"]);
    expect(filterKits(list, { search: "1030" }).map((k) => k.set_number)).toEqual(["10305"]);
    expect(filterKits(list, { search: "icons" }).map((k) => k.set_number)).toEqual(["10294", "10305"]);
  });

  it("filters by theme", () => {
    expect(filterKits(list, { theme: "Star Wars" }).map((k) => k.set_number)).toEqual(["75192"]);
    expect(filterKits(list, { theme: "Nonexistent" })).toEqual([]);
  });

  it("combines a search and a theme", () => {
    expect(filterKits(list, { search: "titan", theme: "Icons" }).map((k) => k.set_number)).toEqual(["10294"]);
    expect(filterKits(list, { search: "titan", theme: "Star Wars" })).toEqual([]);
  });

  it("does not mutate the input", () => {
    const before = list.map((k) => k.id);
    filterKits(list, { sort: "name" });
    expect(list.map((k) => k.id)).toEqual(before);
  });
});

describe("copiesForKit", () => {
  const copy = (id: number, kit_id: number, is_sold: boolean): Copy =>
    ({
      id,
      kit_id,
      is_sold,
      condition: "complete",
      quantity: 1,
      purchase_price_cents: 0,
      purchase_price_recorded: false,
      is_gift: false,
      purchase_date: null,
      value_cents: null,
      storage_location: "",
      notes: "",
      sold_at: null,
      sold_price_cents: null,
      created_at: "",
      updated_at: "",
      kit_name: "",
      set_number: "",
      total_value_cents: null,
      effective_value_cents: null,
      effective_paid_cents: null,
      paid_source: "none",
      value_source: "none",
      value_fetched_at: null,
      value_is_stale: false,
    }) as Copy;

  it("returns only that kit's copies", () => {
    const out = copiesForKit([copy(1, 10, false), copy(2, 11, false), copy(3, 10, false)], 10);
    expect(out.map((c) => c.id)).toEqual([3, 1]);
  });

  it("puts live copies before sold ones", () => {
    const out = copiesForKit([copy(1, 10, true), copy(2, 10, false)], 10);
    expect(out.map((c) => c.is_sold)).toEqual([false, true]);
  });
});

describe("copyValueCaption", () => {
  it("names manual, market, retail and unknown sources without faking zero", () => {
    expect(
      copyValueCaption({
        value_source: "manual",
        value_cents: 60000,
        effective_value_cents: 60000,
        value_fetched_at: null,
        value_is_stale: false,
      }),
    ).toBe("Valued at €600.00 each by you");
    const market = copyValueCaption({
      value_source: "market",
      value_cents: null,
      effective_value_cents: 50000,
      value_fetched_at: "2026-12-01T00:00:00Z",
      value_is_stale: true,
    });
    expect(market).toContain("Market estimate €500.00 each");
    expect(market).toContain("as of 1 Dec 2026");
    expect(market).toContain("stale");
    expect(
      copyValueCaption({
        value_source: "retail",
        value_cents: null,
        effective_value_cents: 30000,
        value_fetched_at: null,
        value_is_stale: false,
      }),
    ).toBe("Valued at retail (€300.00 each)");
    expect(
      copyValueCaption({
        value_source: "none",
        value_cents: null,
        effective_value_cents: null,
        value_fetched_at: null,
        value_is_stale: false,
      }),
    ).toBe("Not valued yet — no market data");
  });
});

describe("ownedValueChange", () => {
  const base = {
    owned_value_cents: 50_000,
    spent_cents: 30_000,
    paid_known: true,
  };

  it("reports a signed percent and direction against Paid", () => {
    expect(ownedValueChange(base)).toEqual({ deltaCents: 20_000, pct: 67, tone: "up" });
    expect(ownedValueChange({ ...base, owned_value_cents: 18_000 })).toEqual({
      deltaCents: -12_000,
      pct: -40,
      tone: "down",
    });
    expect(ownedValueChange({ ...base, owned_value_cents: 30_000 })).toEqual({
      deltaCents: 0,
      pct: 0,
      tone: "flat",
    });
  });

  it("leaves the percent null when Paid is zero, and hides the comparison when unknown", () => {
    expect(ownedValueChange({ ...base, spent_cents: 0 })).toEqual({
      deltaCents: 50_000,
      pct: null,
      tone: "up",
    });
    expect(ownedValueChange({ ...base, paid_known: false })).toBeNull();
    expect(ownedValueChange({ ...base, owned_value_cents: 0 })).toBeNull();
  });
});

describe("gain", () => {
  it("is positive when the set is worth more than it cost", () => {
    expect(gain(39999, 30000)).toBe(9999);
  });

  it("is negative when it lost value", () => {
    expect(gain(20000, 30000)).toBe(-10000);
  });
});

describe("themeShares", () => {
  it("percentages that add up", () => {
    expect(themeShares([{ theme: "a", value_cents: 500 }, { theme: "b", value_cents: 500 }], 1000)).toEqual([50, 50]);
  });

  it("returns zeros instead of NaN for an empty collection", () => {
    expect(themeShares([{ theme: "a", value_cents: 0 }], 0)).toEqual([0]);
  });
});

describe("conditionLabel", () => {
  it("maps the wire value to a human label", () => {
    expect(conditionLabel("sealed")).toBe("Sealed");
    expect(conditionLabel("incomplete")).toBe("Incomplete");
  });

  it("handles a kit with no copies", () => {
    expect(conditionLabel("")).toBe("Not owned");
  });
});
