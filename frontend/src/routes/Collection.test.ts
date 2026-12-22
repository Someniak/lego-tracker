import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import Collection from "./Collection.svelte";
import { kits, stats, themes } from "../lib/stores";
import { priceScan } from "../lib/priceScan";
import type { Kit } from "../lib/types";

const sampleKit: Kit = {
  id: 1,
  set_number: "10305",
  name: "Lion Knights' Castle",
  theme: "Icons",
  release_year: 2022,
  piece_count: 4514,
  minifig_count: 22,
  retail_price_cents: 39999,
  notes: "Attic shelf B",
  created_at: "2026-01-01T00:00:00Z",
  updated_at: "2026-01-01T00:00:00Z",
  owned_count: 2,
  owned_pieces: 9028,
  owned_value_cents: 50000,
  spent_cents: 30000,
  paid_known: true,
  condition: "sealed",
  conditions: [
    { condition: "sealed", copies: 1 },
    { condition: "built", copies: 1 },
  ],
  market_new_cents: 50000,
  market_used_cents: 45000,
  market_fetched_at: "2026-12-01T00:00:00Z",
  market_is_stale: false,
};

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

let target: HTMLElement;
let app: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  localStorage.clear();
  kits.set([sampleKit]);
  stats.set(null);
  themes.set([]);
  priceScan.set({ scanning: false, status: null, report: null, error: "" });
  // jsdom implements no matchMedia, which the modal child reads for reduced motion.
  Object.defineProperty(window, "matchMedia", {
    writable: true,
    value: (query: string) => ({
      matches: false,
      media: query,
      onchange: null,
      addEventListener() {},
      removeEventListener() {},
      addListener() {},
      removeListener() {},
      dispatchEvent: () => false,
    }),
  });
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
  localStorage.clear();
  priceScan.set({ scanning: false, status: null, report: null, error: "" });
  vi.unstubAllGlobals();
});

function mountCollection(): void {
  app = mount(Collection, { target });
  flushSync();
}

describe("collection list view", () => {
  it("toggles from the grid to a detail-dense list and remembers the choice", () => {
    mountCollection();
    const gallery = target.querySelector('a[href="/kit/1"]');
    const galleryText = (gallery!.textContent ?? "").replace(/\s+/g, " ");
    expect(galleryText).toContain("Pieces 9,028");
    expect(galleryText).not.toContain("9,028 /4,514");
    expect(galleryText).not.toContain("9,028 / 4,514");

    const listButton = target.querySelector<HTMLButtonElement>('button[aria-label="List view"]');
    expect(listButton).not.toBeNull();
    listButton!.click();
    flushSync();

    expect(localStorage.getItem("lego-collection-view")).toBe("list");
    const row = target.querySelector("ul li a");
    expect(row).not.toBeNull();
    const text = row!.textContent ?? "";
    expect(text).toContain("Lion Knights' Castle");
    expect(text).toContain("Icons · 2022");
    expect(text).toContain("22 minifigs");
    expect(text).toContain("4,514 pieces/set");
    const flat = text.replace(/\s+/g, " ");
    expect(flat).not.toContain("2 sets");
    expect(flat).toContain("Sealed ×1");
    expect(flat).toContain("Built ×1");
    expect(flat).toContain("Total value €500.00");
    expect(flat).toContain("+67%");
    expect(flat).toContain("+€200.00");
    expect(flat).toContain("(+67%)");
    expect(row!.querySelector('[title="up €200.00 (+67%) vs Paid"]')).not.toBeNull();
    expect(flat).toContain("Paid €300.00");
    expect(flat).toContain("Retail price €399.99");
    expect(flat).toContain("Market New €500.00");
    expect(flat).toContain("Used €450.00");
    expect(flat).toContain("Last updated 1 Dec 2026");
    expect(text).toContain("€399.99");
    expect(text).toContain("€300.00");
    expect(text).toContain("€500.00");
    expect(text).toContain("New €500.00");
    expect(text).toContain("Used €450.00");
    expect(text).toContain("1 Dec 2026");
    expect(text).toContain("Attic shelf B");

    // Reopening the screen respects the saved view.
    unmount(app!);
    app = null;
    mountCollection();
    expect(target.querySelector("ul li a")).not.toBeNull();

    const gridButton = target.querySelector<HTMLButtonElement>('button[aria-label="Grid view"]');
    gridButton!.click();
    flushSync();
    expect(localStorage.getItem("lego-collection-view")).toBe("grid");
    expect(target.querySelector("ul")).toBeNull();
  });

  it("carries the condition count in the tag when only one set is owned", () => {
    kits.set([
      {
        ...sampleKit,
        owned_count: 1,
        owned_pieces: 4514,
        condition: "sealed",
        conditions: [{ condition: "sealed", copies: 1 }],
      },
    ]);
    mountCollection();
    const card = target.querySelector('a[href="/kit/1"]');
    expect(card).not.toBeNull();
    const flat = (card!.textContent ?? "").replace(/\s+/g, " ");
    expect(flat).toContain("Sealed ×1");
    expect(flat).not.toContain("1 set");
  });

  it("hides duplicate retail prices and an empty market line", () => {
    localStorage.setItem("lego-collection-view", "list");
    kits.set([
      {
        ...sampleKit,
        spent_cents: 39999,
        retail_price_cents: 39999,
        market_new_cents: null,
        market_used_cents: null,
      },
    ]);
    mountCollection();
    const card = target.querySelector('a[href="/kit/1"]');
    const flat = (card!.textContent ?? "").replace(/\s+/g, " ");
    expect(flat).toContain("Paid €399.99");
    expect(flat).not.toContain("Retail price");
    expect(flat).not.toContain("Market");
  });

  it("shows the gain amount when Paid is zero so no percentage can be computed", () => {
    localStorage.setItem("lego-collection-view", "list");
    kits.set([{ ...sampleKit, owned_value_cents: 50000, spent_cents: 0, paid_known: true }]);
    mountCollection();
    const row = target.querySelector('a[href="/kit/1"]');
    const flat = (row!.textContent ?? "").replace(/\s+/g, " ");
    expect(flat).toContain("+€500.00");
    expect(flat).not.toContain("+100%");
  });

  it("owns the actions menu and triggers a price rescan", async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = (init?.method ?? "GET").toUpperCase();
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
      if (url === "/api/kits") return json([sampleKit]);
      if (url === "/api/stats") return json(null);
      if (url === "/api/kits/themes") return json([]);
      return json({ error: { code: "not_found", message: "no route" } }, 404);
    });
    vi.stubGlobal("fetch", fetchMock);

    mountCollection();
    const actions = target.querySelector<HTMLButtonElement>('button[aria-haspopup="menu"]');
    expect(actions).not.toBeNull();
    expect(actions!.getAttribute("aria-expanded")).toBe("false");

    actions!.click();
    flushSync();
    expect(actions!.getAttribute("aria-expanded")).toBe("true");
    const menu = target.querySelector('[role="menu"]');
    expect(menu).not.toBeNull();
    expect(menu!.getAttribute("aria-label")).toBe("Collection actions");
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
          (init?.method ?? "GET").toUpperCase() === "POST",
      ),
    ).toBe(true);
    await new Promise((resolve) => setTimeout(resolve, 0));
  });

  it("updates existing entries from the actions menu", async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = (init?.method ?? "GET").toUpperCase();
      if (url === "/api/catalog/refresh-existing" && method === "POST") {
        return json({ total: 1, updated: 1, unchanged: 0, failed: [] });
      }
      if (url === "/api/kits") return json([sampleKit]);
      if (url === "/api/stats") return json(null);
      if (url === "/api/kits/themes") return json([]);
      return json({ error: { code: "not_found", message: "no route" } }, 404);
    });
    vi.stubGlobal("fetch", fetchMock);

    mountCollection();
    target.querySelector<HTMLButtonElement>('button[aria-haspopup="menu"]')!.click();
    flushSync();
    const update = [...target.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')].find(
      (item) => (item.textContent ?? "").includes("Update existing entries"),
    );
    expect(update).toBeDefined();
    update!.click();
    flushSync();

    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
    expect(
      fetchMock.mock.calls.some(
        ([url, init]) =>
          String(url) === "/api/catalog/refresh-existing" &&
          (init?.method ?? "GET").toUpperCase() === "POST",
      ),
    ).toBe(true);
    expect(
      fetchMock.mock.calls.some(
        ([url]) => String(url) === "/api/kits",
      ),
    ).toBe(true);
  });
});
