import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import Dashboard from "./Dashboard.svelte";
import { stats } from "../lib/stores";
import type { PriceList, Stats } from "../lib/types";

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

const statsFixture: Stats = {
  kits: 1,
  copies: 1,
  kit_pieces: 100,
  total_pieces: 100,
  kits_value_cents: 5_000,
  total_value_cents: 5_000,
  total_spent_cents: 4_000,
  total_spent_known: true,
  sold_count: 0,
  sold_value_cents: 0,
  themes: [{ theme: "Icons", kits: 1, pieces: 100, value_cents: 5_000 }],
  by_condition: [
    {
      condition: "sealed",
      copies: 1,
      value_cents: 5_000,
      spent_cents: 4_000,
      spent_known: true,
    },
  ],
};

const priceList: PriceList = {
  rows: [],
  source: "Brickset",
  sources: [],
  stale_after_days: 30,
  totals: {
    copies: 1,
    sealed_boxes: 1,
    opened_boxes: 0,
    sealed_boxes_priced: 0,
    opened_boxes_priced: 0,
    sets: 1,
    sets_priced: 0,
    intro_cents: 0,
    unopened_cents: 0,
    opened_cents: 0,
    combined_cents: 0,
    combined_intro_cents: 0,
    compared_sets: 0,
    unopened_gain_cents: 0,
    opened_gain_cents: 0,
    unopened_gain_pct: null,
    opened_gain_pct: null,
    combined_gain_cents: 0,
    combined_gain_pct: null,
    sealed_sources: [],
    opened_sources: [],
  },
};

let target: HTMLElement;
let app: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  stats.set(statsFixture);
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  stats.set(null);
  target.remove();
  vi.unstubAllGlobals();
});

describe("Dashboard actions menu", () => {
  it("combines export and price updates in one dropdown and triggers a rescan", async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = (init?.method ?? "GET").toUpperCase();
      if (url === "/api/pricing") return json(priceList);
      if (url === "/api/pricing/refresh" && method === "POST") {
        return json({ refreshed: 1, unpriced: 0, total: 1, failed: [], refused: [] });
      }
      if (url === "/api/pricing/refresh-status") {
        return json({
          running: false,
          total: 1,
          completed: 1,
          refreshed: 1,
          unpriced: 0,
          failed: 0,
          current_set: null,
          active_sets: [],
          sources: [],
        });
      }
      if (url === "/api/kits" || url === "/api/kits/themes") return json([]);
      if (url === "/api/stats") return json(statsFixture);
      return json({ error: { code: "not_found", message: "no route" } }, 404);
    });
    vi.stubGlobal("fetch", fetchMock);

    app = mount(Dashboard, { target });
    flushSync();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();

    const actions = target.querySelector<HTMLButtonElement>('button[aria-haspopup="menu"]');
    expect(target.textContent).toContain("Up €10.00 (+25%) vs paid");
    expect(actions).not.toBeNull();
    expect(actions!.getAttribute("aria-expanded")).toBe("false");

    actions!.click();
    flushSync();
    expect(actions!.getAttribute("aria-expanded")).toBe("true");
    const menu = target.querySelector('[role="menu"]');
    expect(menu).not.toBeNull();
    expect(menu!.textContent).toContain("Export to Excel");
    expect(menu!.textContent).toContain("Update prices");
    expect(menu!.querySelector('a[role="menuitem"]')?.getAttribute("href")).toBe("/api/export.xlsx");

    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    flushSync();
    expect(target.querySelector('[role="menu"]')).toBeNull();
    expect(document.activeElement).toBe(actions);

    actions!.click();
    flushSync();
    const update = [...target.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')].find(
      (item) => item.tagName === "BUTTON" && (item.textContent ?? "").includes("Update prices"),
    );
    expect(update).toBeDefined();
    update!.click();
    flushSync();
    expect(target.querySelector('[role="menu"]')).toBeNull();

    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
    expect(
      fetchMock.mock.calls.some(
        ([url, init]) =>
          String(url) === "/api/pricing/refresh" &&
          ((init?.method ?? "GET").toUpperCase() === "POST"),
      ),
    ).toBe(true);
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
});
