import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import PriceOverview from "./PriceOverview.svelte";
import { stats } from "../lib/stores";
import { priceScan, rescanAll } from "../lib/priceScan";
import type { PriceList, RescanReport, RescanStatus, Stats } from "../lib/types";

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

const priceList: PriceList = {
  rows: [
    {
      kit_id: 7,
      set_number: "10305",
      name: "Lion Knights' Castle",
      theme: "Icons",
      owned_count: 2,
      intro_cents: 39_999,
      intro_source: "catalog",
      intro_is_estimate: false,
      unopened_cents: 36_200,
      opened_cents: 38_700,
      sealed_sources: [{ source: "brickset", label: "Brickset", cents: 36_200 }],
      opened_sources: [{ source: "brickset", label: "Brickset", cents: 38_700 }],
      market_sources: ["brickset"],
      market_listings: null,
      fetched_at: "2020-01-01T10:00:00+00:00",
      is_stale: true,
      has_price: true,
      refused_sources: [],
    },
  ],
  source: "Brickset",
  sources: [{ id: "brickset", label: "Brickset", primary: true, priced_sets: 1 }],
  stale_after_days: 30,
  totals: {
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
  },
};

const statsFixture: Stats = {
  kits: 2,
  copies: 3,
  kit_pieces: 100,
  total_pieces: 100,
  kits_value_cents: 74_900,
  total_value_cents: 74_900,
  total_spent_cents: 60_000,
  total_spent_known: true,
  sold_count: 0,
  sold_value_cents: 0,
  themes: [{ theme: "Icons", kits: 2, pieces: 100, value_cents: 74_900 }],
  by_condition: [
    {
      condition: "sealed",
      copies: 1,
      value_cents: 36_200,
      spent_cents: 30_000,
      spent_known: true,
    },
    {
      condition: "complete",
      copies: 1,
      value_cents: 38_700,
      spent_cents: 30_000,
      spent_known: true,
    },
  ],
};

const runningStatus: RescanStatus = {
  running: true,
  total: 27,
  completed: 5,
  refreshed: 3,
  unpriced: 1,
  failed: 1,
  current_set: "75192",
  active_sets: [{ set_number: "75192", name: "Millennium Falcon" }],
  sources: [
    { id: "brickowl-api", label: "BrickOwl", active: 2, queried: 5 },
    { id: "brickset", label: "Brickset", active: 1, queried: 5 },
  ],
};

let target: HTMLElement;
let app: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  stats.set(statsFixture);
  priceScan.set({ scanning: false, status: null, report: null, error: "" });
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  stats.set(null);
  priceScan.set({ scanning: false, status: null, report: null, error: "" });
  target.remove();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

function refreshDbResponses(url: string): Response | null {
  if (url === "/api/kits" || url === "/api/kits/themes") return json([]);
  if (url === "/api/stats") return json(statsFixture);
  if (url === "/api/pricing") return json(priceList);
  return null;
}

describe("PriceOverview", () => {
  it("reconciles sealed and opened price columns with dashboard worth and paid without scanning on mount", async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = (init?.method ?? "GET").toUpperCase();
      expect(method).toBe("GET");
      return refreshDbResponses(url) ?? json({ error: { code: "not_found", message: "no route" } }, 404);
    });
    vi.stubGlobal("fetch", fetchMock);

    app = mount(PriceOverview, { target });
    flushSync();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();

    const text = target.textContent ?? "";
    expect(text).toContain("Current prices");
    expect(text).toContain("Sealed today");
    expect(text).toContain("Opened today");
    expect(text).not.toContain("Sealed + opened");
    expect(text).toContain("€362.00");
    expect(text).toContain("€387.00");
    expect(text).not.toContain("€749.00");
    expect(text).toContain("1 sealed set owned");
    expect(text).toContain("1 opened set owned");
    expect(text).toContain("Paid €300.00");
    expect(text.replace(/\s+/g, " ")).toContain(
      "These totals match Collection worth and Spent on kits above.",
    );
    expect(text).toContain("up €62.00 (+21%)");
    expect(text).toContain("up €87.00 (+29%)");
    expect(text).not.toContain("Paid €600.00");
    expect(text.replace(/\s+/g, " ")).toContain("1 set needs a fresh quote");
    expect(text).not.toContain("introduction");
    expect(target.querySelector("table")).toBeNull();
    expect(text).not.toContain("Price sources");
    expect(text).not.toContain("Lion Knights' Castle");
    expect(fetchMock.mock.calls.some(([u]) => String(u) === "/api/pricing/refresh")).toBe(false);
  });

  it("runs an update with live progress, then shows the final report", async () => {
    const report: RescanReport = {
      refreshed: 25,
      unpriced: 1,
      total: 27,
      failed: [
        { set_number: "75192", code: "price_not_found", message: "That set is not on a price source." },
      ],
      refused: [{ id: "brickowl", label: "BrickOwl", sets: 26 }],
    };
    let resolveRefresh!: (response: Response) => void;
    const pendingRefresh = new Promise<Response>((resolve) => {
      resolveRefresh = resolve;
    });

    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = (init?.method ?? "GET").toUpperCase();
      if (url === "/api/pricing/refresh" && method === "POST") return pendingRefresh;
      if (url === "/api/pricing/refresh-status") return json(runningStatus);
      return refreshDbResponses(url) ?? json({ error: { code: "not_found", message: "no route" } }, 404);
    });
    vi.stubGlobal("fetch", fetchMock);

    app = mount(PriceOverview, { target });
    flushSync();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
    vi.useFakeTimers();

    void rescanAll();
    flushSync();
    for (let i = 0; i < 4; i++) await vi.advanceTimersByTimeAsync(0);
    flushSync();

    const live = target.textContent ?? "";
    expect(live).toContain("Updating prices…");
    expect(live).toContain("5 / 27 sets");
    expect(live).toContain("Scanning 5 of 27 sets");
    expect(live).toContain("Sets being queried:");
    expect(live).toContain("75192");
    expect(live).toContain("Millennium Falcon");
    expect(live).toContain("APIs queried:");
    expect(live).toContain("BrickOwl · 2 active");
    expect(live).toContain("Brickset · 1 active");
    const bar = target.querySelector('[role="progressbar"][aria-label="Price update progress"]');
    expect(bar?.getAttribute("aria-valuenow")).toBe("5");
    expect(bar?.getAttribute("aria-valuemax")).toBe("27");
    expect(
      fetchMock.mock.calls.some(([u]) => String(u) === "/api/pricing/refresh-status"),
    ).toBe(true);

    resolveRefresh(json(report));
    for (let i = 0; i < 6; i++) await vi.advanceTimersByTimeAsync(0);
    flushSync();

    const done = target.textContent ?? "";
    expect(done).not.toContain("Updating prices…");
    expect(done).toContain("Rescanned 25 of 27 sets");
    expect(done).toContain("1 had no price");
    expect(done).toContain("1 failed");
    expect(done).toContain("BrickOwl refused 26 sets");
    expect(done).toContain("That set is not on a price source.");
  });
});
