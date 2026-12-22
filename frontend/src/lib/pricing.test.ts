import { describe, expect, it } from "vitest";
import {
  deltaTone,
  estimateCaption,
  filterPrices,
  gainLine,
  labelFor,
  meanWorkings,
  needsRescan,
  oldestQuote,
  priceDelta,
  priceDeltaPct,
  refusedLine,
  rescanSummary,
  scanProgressPct,
  scanStatusLabel,
  signedPct,
  sortPrices,
  sourceList,
  TYPICAL_WINDOW_DAYS,
  typicalPrices,
} from "./pricing";
import type { PriceHistoryPoint, PriceRow, PriceTotals, RescanReport, RescanStatus } from "./types";

function row(over: Partial<PriceRow> = {}): PriceRow {
  return {
    kit_id: 1,
    set_number: "10305",
    name: "Lion Knights' Castle",
    theme: "Icons",
    owned_count: 1,
    intro_cents: 39_999,
    intro_source: "catalog",
    intro_is_estimate: false,
    unopened_cents: 36_200,
    opened_cents: 38_700,
    sealed_sources: [{ source: "brickset", label: "Brickset", cents: 36_200 }],
    opened_sources: [{ source: "brickset", label: "Brickset", cents: 38_700 }],
    market_sources: ["brickset"],
    market_listings: null,
    fetched_at: "2026-12-01T10:00:00+00:00",
    is_stale: false,
    has_price: true,
    refused_sources: [],
    ...over,
  };
}

function totals(over: Partial<PriceTotals> = {}): PriceTotals {
  return {
    copies: 2,
    sealed_boxes: 1,
    opened_boxes: 1,
    sealed_boxes_priced: 1,
    opened_boxes_priced: 1,
    sets: 1,
    sets_priced: 1,
    intro_cents: 79_998,
    unopened_cents: 36_200,
    opened_cents: 38_700,
    combined_cents: 74_900,
    combined_intro_cents: 79_998,
    compared_sets: 1,
    unopened_gain_cents: -3_799,
    opened_gain_cents: -1_299,
    unopened_gain_pct: -9,
    opened_gain_pct: -3,
    combined_gain_cents: -5_098,
    combined_gain_pct: -6,
    sealed_sources: [{ id: "brickset", label: "Brickset", sets: 1 }],
    opened_sources: [{ id: "brickset", label: "Brickset", sets: 1 }],
    ...over,
  };
}

function report(over: Partial<RescanReport> = {}): RescanReport {
  return {
    refreshed: 1,
    unpriced: 0,
    failed: [],
    total: 1,
    refused: [],
    ...over,
  };
}

describe("priceDelta", () => {
  it("is signed, so a loss is not a zero", () => {
    expect(priceDelta(39_999, 36_200)).toBe(-3_799);
    expect(priceDelta(10_000, 12_500)).toBe(2_500);
  });

  it("is null when either side is unknown, never a fake zero", () => {
    expect(priceDelta(null, 36_200)).toBeNull();
    expect(priceDelta(39_999, null)).toBeNull();
    expect(priceDelta(null, null)).toBeNull();
  });
});

describe("priceDeltaPct", () => {
  it("rounds to whole percent", () => {
    // 39,999 → 36,200 is a 9.5% drop.
    expect(priceDeltaPct(39_999, 36_200)).toBe(-9);
    expect(priceDeltaPct(10_000, 12_500)).toBe(25);
  });

  it("refuses to divide by nothing", () => {
    expect(priceDeltaPct(0, 12_500)).toBeNull();
    expect(priceDeltaPct(null, 12_500)).toBeNull();
    expect(priceDeltaPct(10_000, null)).toBeNull();
  });
});

describe("deltaTone", () => {
  it("names the direction so colour is not the only cue", () => {
    expect(deltaTone(500)).toBe("up");
    expect(deltaTone(-500)).toBe("down");
    expect(deltaTone(0)).toBe("flat");
    expect(deltaTone(null)).toBe("none");
  });
});

describe("needsRescan", () => {
  it("picks up sets with no price and sets with a stale quote", () => {
    const rows = [
      row({ set_number: "1" }),
      row({ set_number: "2", has_price: false, fetched_at: null }),
      row({ set_number: "3", is_stale: true }),
    ];
    expect(needsRescan(rows).map((r) => r.set_number)).toEqual(["2", "3"]);
  });

  it("leaves a fresh quote alone, because the cache exists to avoid the request", () => {
    expect(needsRescan([row()])).toEqual([]);
  });
});

describe("oldestQuote", () => {
  it("returns the earliest timestamp, which is what 'as of' means", () => {
    const rows = [
      row({ fetched_at: "2026-12-05T00:00:00+00:00" }),
      row({ fetched_at: "2026-11-01T00:00:00+00:00" }),
      row({ fetched_at: null }),
    ];
    expect(oldestQuote(rows)).toBe("2026-11-01T00:00:00+00:00");
  });

  it("is null when nothing has been looked up", () => {
    expect(oldestQuote([row({ fetched_at: null })])).toBeNull();
  });
});

describe("sortPrices", () => {
  it("sorts by set number numerically", () => {
    const rows = [
      row({ set_number: "10305" }),
      row({ set_number: "75192" }),
      row({ set_number: "1023" }),
    ];
    expect(sortPrices(rows, "set").map((r) => r.set_number)).toEqual(["1023", "10305", "75192"]);
  });

  it("pushes unpriced sets to the end rather than treating them as zero", () => {
    const rows = [
      row({ set_number: "1", unopened_cents: null, has_price: false }),
      row({ set_number: "2", unopened_cents: 12_500 }),
      row({ set_number: "3", unopened_cents: 5_000 }),
    ];
    expect(sortPrices(rows, "unopened").map((r) => r.set_number)).toEqual(["2", "3", "1"]);
  });

  it("sorts a gain view by the signed difference", () => {
    const rows = [
      row({ set_number: "1", intro_cents: 10_000, unopened_cents: 9_000 }),
      row({ set_number: "2", intro_cents: 10_000, unopened_cents: 15_000 }),
    ];
    expect(sortPrices(rows, "gain").map((r) => r.set_number)).toEqual(["2", "1"]);
  });
});

describe("filterPrices", () => {
  it("matches name, number or theme", () => {
    const rows = [row(), row({ set_number: "75192", name: "Millennium Falcon", theme: "Star Wars" })];
    expect(filterPrices(rows, "falcon").map((r) => r.set_number)).toEqual(["75192"]);
    expect(filterPrices(rows, "10305").map((r) => r.set_number)).toEqual(["10305"]);
    expect(filterPrices(rows, "icons").map((r) => r.set_number)).toEqual(["10305"]);
  });

  it("returns everything for a blank search", () => {
    const rows = [row(), row()];
    expect(filterPrices(rows, "   ")).toHaveLength(2);
  });
});

describe("labelFor", () => {
  it("uses the provider-supplied label and falls back to the dynamic id", () => {
    expect(labelFor("brickset", "Brickset")).toBe("Brickset");
    expect(labelFor("new-provider")).toBe("new-provider");
  });
});

describe("sourceList", () => {
  it("names one source plainly and joins several", () => {
    expect(
      sourceList([{ source: "brickowl", label: "BrickOwl", cents: 45_183 }]),
    ).toBe("BrickOwl");
    expect(
      sourceList([
        { source: "brickset", label: "Brickset", cents: 35_900 },
        { source: "brickowl", label: "BrickOwl", cents: 45_183 },
      ]),
    ).toBe("Brickset and BrickOwl");
  });

  it("is empty when nothing contributed, so no source is implied", () => {
    expect(sourceList([])).toBe("");
  });
});

describe("meanWorkings", () => {
  it("shows every figure behind a mean, with its source", () => {
    const text = meanWorkings([
      { source: "brickset", label: "Brickset", cents: 35_900 },
      { source: "brickowl", label: "BrickOwl", cents: 45_183 },
    ]);
    expect(text).toContain("Brickset");
    expect(text).toContain("359.00");
    expect(text).toContain("BrickOwl");
    expect(text).toContain("451.83");
  });

  it("is empty for a single figure: there is nothing to average", () => {
    expect(
      meanWorkings([{ source: "brickset", label: "Brickset", cents: 36_200 }]),
    ).toBe("");
    expect(meanWorkings([])).toBe("");
  });
});

describe("signedPct", () => {
  it("keeps the sign so a drop cannot read as a rise", () => {
    expect(signedPct(5)).toBe("+5%");
    expect(signedPct(-5)).toBe("-5%");
    expect(signedPct(0)).toBe("0%");
  });

  it("is empty when there is nothing to divide by", () => {
    expect(signedPct(null)).toBe("");
  });
});

describe("gainLine", () => {
  it("carries the direction as a word, the amount and the percentage", () => {
    expect(gainLine(-3_799, -9)).toBe("down €37.99 (-9%)");
    expect(gainLine(2_500, 25)).toBe("up €25.00 (+25%)");
    expect(gainLine(0, 0)).toBe("level €0.00 (0%)");
  });

  it("drops the percentage entirely when there is no base", () => {
    expect(gainLine(-3_799, null)).toBe("down €37.99");
  });
});

describe("estimateCaption", () => {
  it("says when the estimate is partial, and how many sets are missing", () => {
    const result = estimateCaption(totals({ sets: 11, sets_priced: 8 }));
    expect(result.partial).toBe(true);
    expect(result.unpriced).toBe(3);
    expect(result.text).toContain("8 of 11");
  });

  it("says so plainly when every set is priced", () => {
    const result = estimateCaption(totals({ sets: 4, sets_priced: 4 }));
    expect(result.partial).toBe(false);
    expect(result.text).toContain("all 4");
  });

  it("handles an empty collection and an unowned one without dividing by nothing", () => {
    expect(estimateCaption(totals({ sets: 0, sets_priced: 0 })).text).toContain("No sets");
    expect(estimateCaption(totals({ copies: 0 })).text).toContain("No boxes owned");
  });
});

describe("rescanSummary", () => {
  it("keeps a clean run to one clause", () => {
    expect(rescanSummary(report({ refreshed: 8, total: 8 }))).toBe("Rescanned 8 of 8 sets.");
  });

  it("says how many were read but had no price, rather than counting them as refreshed", () => {
    const text = rescanSummary(report({ refreshed: 6, unpriced: 2, total: 8 }));
    expect(text).toContain("Rescanned 6 of 8 sets");
    expect(text).toContain("2 had no price");
  });

  it("adds the failure count when a page could not be read", () => {
    const text = rescanSummary(
      report({
        refreshed: 5,
        total: 8,
        failed: [{ set_number: "10305", code: "upstream", message: "429" }],
      }),
    );
    expect(text).toContain("1 failed");
  });

  it("reads as one set when there is only one", () => {
    expect(rescanSummary(report())).toBe("Rescanned 1 of 1 set.");
  });
});

describe("scan progress helpers", () => {
  const status = (over: Partial<RescanStatus> = {}): RescanStatus => ({
    running: true,
    total: 27,
    completed: 5,
    refreshed: 3,
    unpriced: 1,
    failed: 1,
    current_set: "75192",
    active_sets: [{ set_number: "75192", name: "Millennium Falcon" }],
    sources: [],
    ...over,
  });

  it("is indeterminate while preparing and determinate once the total is known", () => {
    expect(scanProgressPct(null)).toBeNull();
    expect(scanProgressPct(status({ total: 0, completed: 0 }))).toBeNull();
    expect(scanProgressPct(status())).toBe(19);
    expect(scanProgressPct(status({ running: false }))).toBeNull();
  });

  it("names the current set while scanning", () => {
    expect(scanStatusLabel(status())).toBe("Scanning 5 of 27 sets");
    expect(scanStatusLabel(status({ active_sets: [], current_set: "75192" }))).toBe(
      "Scanning 5 of 27 sets · 75192",
    );
    expect(scanStatusLabel(status({ active_sets: [], current_set: null }))).toBe(
      "Scanning 5 of 27 sets",
    );
    expect(scanStatusLabel(status({ total: 0 }))).toBe("Preparing price update…");
    expect(scanStatusLabel(status({ running: false }))).toBe("Preparing price update…");
  });

  it("shows how many sets are in flight when concurrent", () => {
    expect(
      scanStatusLabel(
        status({
          active_sets: [
            { set_number: "75192", name: "Millennium Falcon" },
            { set_number: "10305", name: "Lion Knights' Castle" },
            { set_number: "10276", name: "Colosseum" },
          ],
        }),
      ),
    ).toBe("Scanning 5 of 27 sets · 3 in flight");
  });
});

describe("typicalPrices", () => {
  function historyPoint(
    fetched_at: string,
    unopened_cents: number | null,
    opened_cents: number | null,
    sealed_sources: PriceHistoryPoint["sealed_sources"] = [],
    opened_sources: PriceHistoryPoint["opened_sources"] = [],
  ): PriceHistoryPoint {
    return {
      fetched_at,
      intro_cents: null,
      unopened_cents,
      opened_cents,
      sealed_sources,
      opened_sources,
      market_sources: [],
      market_listings: null,
      is_stale: false,
    };
  }

  it("takes the median of the latest three daily closes and ignores older days", () => {
    const source = (id: string, label: string, cents: number) => ({ source: id, label, cents });
    const typical = typicalPrices([
      historyPoint(
        "2026-12-20T16:00:00Z",
        3000,
        5000,
        [source("brickowl-api", "BrickOwl", 3000)],
        [source("brickowl-api", "BrickOwl", 5000)],
      ),
      // An earlier rescan on the same day must not weight that day.
      historyPoint(
        "2026-12-20T10:00:00Z",
        9000,
        6000,
        [source("brickowl-api", "BrickOwl", 9000)],
        [source("brickset", "Brickset", 6000)],
      ),
      historyPoint(
        "2026-12-19T10:00:00Z",
        1000,
        7000,
        [source("brickset", "Brickset", 1000)],
        [source("brickset", "Brickset", 7000)],
      ),
      historyPoint(
        "2026-12-18T10:00:00Z",
        2000,
        null,
        [source("brickowl-api", "BrickOwl", 2000)],
      ),
      historyPoint("2026-12-17T10:00:00Z", 9999, 9999),
    ]);

    expect(typical.windowDays).toBe(TYPICAL_WINDOW_DAYS);
    expect(typical.latestAt).toBe("2026-12-20T16:00:00Z");
    expect(typical.snapshots).toBe(4);
    expect(typical.new.cents).toBe(2000);
    expect(typical.new.sampleDays).toBe(3);
    expect(typical.new.sources).toEqual(["BrickOwl", "Brickset"]);
    // Used has only two daily closes: mean of the middle two (5000, 7000).
    expect(typical.used.cents).toBe(6000);
    expect(typical.used.sampleDays).toBe(2);
    expect(typical.used.sources).toEqual(["BrickOwl", "Brickset"]);
  });

  it("uses the single daily close when only one day exists, and null when all values are missing", () => {
    const one = typicalPrices([historyPoint("2026-12-20T10:00:00Z", 4200, null)]);
    expect(one.new.cents).toBe(4200);
    expect(one.used.cents).toBeNull();
    expect(one.new.sampleDays).toBe(1);

    const empty = typicalPrices([]);
    expect(empty.new.cents).toBeNull();
    expect(empty.latestAt).toBeNull();
  });
});

describe("refusedLine", () => {
  it("is empty when every source answered", () => {
    expect(refusedLine([])).toBe("");
  });

  it("names the source and how many sets it refused", () => {
    expect(refusedLine([{ id: "brickowl", label: "BrickOwl", sets: 3 }])).toBe(
      "BrickOwl refused 3 sets",
    );
  });

  it("keeps one source's count singular and lists several", () => {
    expect(refusedLine([{ id: "brickowl", label: "BrickOwl", sets: 1 }])).toBe(
      "BrickOwl refused 1 set",
    );
    expect(
      refusedLine([
        { id: "brickowl", label: "BrickOwl", sets: 2 },
        { id: "brickset", label: "Brickset", sets: 1 },
      ]),
    ).toBe("BrickOwl refused 2 sets; Brickset refused 1 set");
  });
});
