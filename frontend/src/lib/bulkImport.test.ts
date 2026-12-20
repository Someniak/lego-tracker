import { describe, expect, it } from "vitest";
import { IMPORT_LIMIT, importCopy, planImport, setKey, splitSetList } from "./bulkImport";

describe("splitSetList", () => {
  it("accepts the separators a real paste arrives with", () => {
    expect(splitSetList("10305, 75192; 10276\n10294")).toEqual([
      "10305",
      "75192",
      "10276",
      "10294",
    ]);
  });

  it("drops the blank cells a spreadsheet column brings", () => {
    expect(splitSetList("10305,, ,\n\n75192,")).toEqual(["10305", "75192"]);
  });

  it("splits a space-separated list, since a set number never holds a space", () => {
    expect(splitSetList("10305 75192")).toEqual(["10305", "75192"]);
  });
});

describe("setKey", () => {
  it("treats the bare number and the catalog's variant as one set", () => {
    expect(setKey("10305")).toBe(setKey("10305-1"));
    expect(setKey(" 10305-1 ")).toBe(setKey("10305"));
  });

  it("keeps a different variant distinct", () => {
    expect(setKey("10305-2")).not.toBe(setKey("10305-1"));
  });

  it("ignores case, because set numbers get pasted from all sorts of places", () => {
    expect(setKey("sw0001a")).toBe(setKey("SW0001A"));
  });
});

describe("planImport", () => {
  it("keeps the paste order and hands every ready entry to the importer", () => {
    const plan = planImport("75192, 10305, 10294", []);
    expect(plan.ready.map((entry) => entry.input)).toEqual(["75192", "10305", "10294"]);
    expect(plan.counts.ready).toBe(3);
    expect(plan.skipped).toEqual([]);
  });

  it("imports a set once when the same number appears in both forms", () => {
    const plan = planImport("10305, 10305-1", []);
    expect(plan.ready.map((entry) => entry.key)).toEqual(["10305-1"]);
    expect(plan.skipped).toStrictEqual([
      { input: "10305-1", key: "10305-1", skip: "duplicate" },
    ]);
    expect(plan.counts.duplicate).toBe(1);
  });

  it("skips sets already in the collection without spending a lookup on them", () => {
    // Stored as the catalog's variant; pasted as the bare number.
    const plan = planImport("10305, 75192", ["10305-1"]);
    expect(plan.ready.map((entry) => entry.key)).toEqual(["75192-1"]);
    expect(plan.counts.owned).toBe(1);
    expect(plan.skipped[0].skip).toBe("owned");
  });

  it("matches an owned kit added by hand under the bare number", () => {
    const plan = planImport("10305-1", ["10305"]);
    expect(plan.ready).toHaveLength(0);
    expect(plan.counts.owned).toBe(1);
  });

  it("names an unusable token as invalid rather than as a duplicate", () => {
    const plan = planImport("10305, not a set!, 10305", []);
    // "not", "a" and "set!" cannot be set numbers — a word without a digit is not
    // worth a catalog request — and none of them is reported as a duplicate.
    expect(plan.counts.invalid).toBe(3);
    expect(plan.counts.duplicate).toBe(1);
    expect(plan.ready.map((entry) => entry.input)).toEqual(["10305"]);
  });

  it("accepts a set number that mixes letters and digits", () => {
    expect(planImport("SW0001A", []).counts.ready).toBe(1);
  });

  it("rejects a number longer than the backend accepts", () => {
    const tooLong = "1".repeat(33);
    expect(planImport(tooLong, []).counts.invalid).toBe(1);
  });

  it("stopping at the limit leaves the rest marked, not silently dropped", () => {
    const text = Array.from({ length: IMPORT_LIMIT + 2 }, (_, i) => String(10000 + i)).join(",");
    const plan = planImport(text, []);
    expect(plan.ready).toHaveLength(IMPORT_LIMIT);
    expect(plan.counts.overLimit).toBe(2);
    expect(plan.counts.ready + plan.counts.overLimit).toBe(IMPORT_LIMIT + 2);
  });

  it("returns an empty plan for empty input, so the button can be disabled", () => {
    const plan = planImport("  \n , ", []);
    expect(plan.ready).toHaveLength(0);
    expect(plan.skipped).toHaveLength(0);
  });
});

describe("importCopy", () => {
  it("is one box with no money attached, so worth falls back to the RRP", () => {
    expect(importCopy("sealed")).toEqual({
      condition: "sealed",
      quantity: 1,
      purchase_price_cents: null,
      is_gift: false,
      purchase_date: null,
      value_cents: null,
      storage_location: "",
      notes: "",
    });
  });
});
