import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import KitDetail from "./KitDetail.svelte";
import type { Copy, Kit, KitPriceHistory } from "../lib/types";

function json(body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status: 200,
    headers: { "content-type": "application/json" },
  });
}

const kit: Kit = {
  id: 30,
  set_number: "10305",
  name: "Lion Knights' Castle",
  theme: "Icons",
  release_year: 2022,
  piece_count: 4514,
  minifig_count: 22,
  retail_price_cents: 39999,
  notes: "",
  created_at: "2026-01-01T00:00:00Z",
  updated_at: "2026-01-01T00:00:00Z",
  owned_count: 0,
  owned_pieces: 0,
  owned_value_cents: 0,
  spent_cents: 0,
  paid_known: false,
  condition: "",
  conditions: [],
  market_new_cents: 37000,
  market_used_cents: 39500,
  market_fetched_at: "2026-12-20T10:00:00Z",
  market_is_stale: false,
};

const history: KitPriceHistory = {
  kit_id: 30,
  set_number: "10305",
  history: [
    {
      fetched_at: "2026-12-20T10:00:00Z",
      intro_cents: 39999,
      unopened_cents: 37000,
      opened_cents: 39500,
      sealed_sources: [{ source: "brickowl-api", label: "BrickOwl", cents: 37000 }],
      opened_sources: [{ source: "brickset", label: "Brickset", cents: 39500 }],
      market_sources: ["brickowl-api", "brickset"],
      market_listings: 4,
      is_stale: false,
    },
    {
      fetched_at: "2026-12-01T10:00:00Z",
      intro_cents: 39999,
      unopened_cents: 36200,
      opened_cents: 38700,
      sealed_sources: [{ source: "brickset", label: "Brickset", cents: 36200 }],
      opened_sources: [{ source: "brickset", label: "Brickset", cents: 38700 }],
      market_sources: ["brickset"],
      market_listings: null,
      is_stale: true,
    },
  ],
};

let target: HTMLElement;
let app: ReturnType<typeof mount> | null = null;

beforeEach(() => {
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
  vi.unstubAllGlobals();
});

describe("KitDetail prices", () => {
  it("shows current market prices and retained price history", async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === "/api/kits/30") return json(kit);
      if (url === "/api/kits/30/copies") return json([]);
      if (url === "/api/kits/30/prices") return json(history);
      return json({ error: { code: "not_found", message: "no route" } });
    });
    vi.stubGlobal("fetch", fetchMock);

    app = mount(KitDetail, { target, props: { id: 30 } });
    flushSync();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();

    const text = (target.textContent ?? "").replace(/\s+/g, " ");
    expect(text).toContain("Market prices");
    expect(text).toContain("New 3-day median €370.00");
    expect(text).toContain("Used 3-day median €395.00");
    expect(text).toContain("Latest");
    expect(text).toContain("Price history");
    expect(target.querySelector("details")?.open).toBe(false);
    expect(text).toContain("2 snapshots");
    expect(text).toContain("3-day median");
    expect(text).toContain("Price trend");
    expect(text).toContain("€362.00");
    expect(text).toContain("€387.00");
    expect(text).toContain("BrickOwl €370.00");
    expect(text).toContain("Brickset €395.00");
    expect(text).toContain("Brickset €362.00");
    expect(text).toContain("Brickset €387.00");
    expect(text).not.toContain("BrickOwl · Brickset");
    expect(text).toContain("stale");
    expect(text).toContain("Retail price €399.99");
    expect(fetchMock.mock.calls.some(([u]) => String(u) === "/api/kits/30/prices")).toBe(true);

    const actions = target.querySelector<HTMLButtonElement>('button[aria-haspopup="menu"]');
    expect(actions).not.toBeNull();
    actions!.click();
    flushSync();
    const menu = target.querySelector('[role="menu"]');
    expect(menu).not.toBeNull();
    expect(menu!.getAttribute("aria-label")).toBe("Set actions");
    expect(menu!.textContent).toContain("Refresh prices");
    expect(menu!.textContent).toContain("Refresh set details");
  });

  it("refreshes prices and set details from the actions menu", async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = (init?.method ?? "GET").toUpperCase();
      if (url === "/api/kits/30") return json(kit);
      if (url === "/api/kits/30/copies") return json([]);
      if (url === "/api/kits/30/prices") return json(history);
      if (method === "POST" && url === "/api/pricing/10305/refresh") return json({});
      if (method === "POST" && url === "/api/kits/30/refresh-details") {
        return json({ changed: true, kit });
      }
      if (url === "/api/kits") return json([kit]);
      if (url === "/api/stats") return json({});
      if (url === "/api/kits/themes") return json([]);
      return json({ error: { code: "not_found", message: "no route" } }, 404);
    });
    vi.stubGlobal("fetch", fetchMock);

    app = mount(KitDetail, { target, props: { id: 30 } });
    flushSync();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();

    const actions = () =>
      target.querySelector<HTMLButtonElement>('button[aria-haspopup="menu"]')!;
    const menuItem = (label: string) =>
      [...target.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')].find((item) =>
        (item.textContent ?? "").includes(label),
      )!;

    actions().click();
    flushSync();
    menuItem("Refresh prices").click();
    flushSync();
    await new Promise((resolve) => setTimeout(resolve, 0));
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
    expect(
      fetchMock.mock.calls.some(
        ([url, init]) =>
          String(url) === "/api/pricing/10305/refresh" &&
          (init?.method ?? "GET").toUpperCase() === "POST",
      ),
    ).toBe(true);

    actions().click();
    flushSync();
    menuItem("Refresh set details").click();
    flushSync();
    await new Promise((resolve) => setTimeout(resolve, 0));
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
    expect(
      fetchMock.mock.calls.some(
        ([url, init]) =>
          String(url) === "/api/kits/30/refresh-details" &&
          (init?.method ?? "GET").toUpperCase() === "POST",
      ),
    ).toBe(true);
  });

  it("paginates price history when expanded", async () => {
    const times = [
      "2026-12-20T16:18:00Z",
      "2026-12-20T16:01:00Z",
      "2026-12-20T15:37:00Z",
      "2026-12-20T15:20:00Z",
      "2026-12-20T14:25:00Z",
      "2026-12-20T12:21:00Z",
    ];
    const pages = times.map((fetched_at, index) => ({
      ...history.history[0],
      fetched_at,
      unopened_cents: (index + 1) * 1000,
      opened_cents: (index + 1) * 500,
      sealed_sources: [{ source: "brickset", label: "Brickset", cents: (index + 1) * 1000 }],
      opened_sources: [{ source: "brickset", label: "Brickset", cents: (index + 1) * 500 }],
    }));
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === "/api/kits/30") return json(kit);
      if (url === "/api/kits/30/copies") return json([]);
      if (url === "/api/kits/30/prices") {
        return json({ kit_id: 30, set_number: "10305", history: pages });
      }
      return json({ error: { code: "not_found", message: "no route" } }, 404);
    });
    vi.stubGlobal("fetch", fetchMock);

    app = mount(KitDetail, { target, props: { id: 30 } });
    flushSync();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();
    (target.querySelector("details") as HTMLDetailsElement).open = true;
    flushSync();

    const button = (label: string) =>
      [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) =>
        (b.textContent ?? "").includes(label),
      )!;
    const text = () => (target.textContent ?? "").replace(/\s+/g, " ");

    expect(text()).toContain("Page 1 of 2");
    expect(text()).toContain("New €10.00");
    expect(text()).not.toContain("New €60.00");
    expect(button("Newer").disabled).toBe(true);
    expect(button("Older").disabled).toBe(false);

    button("Older").click();
    flushSync();
    expect(text()).toContain("Page 2 of 2");
    expect(text()).toContain("New €60.00");
    expect(text()).not.toContain("New €10.00");
    expect(button("Newer").disabled).toBe(false);
    expect(button("Older").disabled).toBe(true);

    button("Newer").click();
    flushSync();
    expect(text()).toContain("Page 1 of 2");
    expect(text()).toContain("New €10.00");
  });

  it("shows the gain under Total value rather than Paid", async () => {
    const copy: Copy = {
      id: 1,
      kit_id: 30,
      condition: "complete",
      quantity: 2,
      purchase_price_cents: 3999,
      purchase_price_recorded: true,
      is_gift: false,
      purchase_date: null,
      value_cents: null,
      storage_location: "",
      notes: "",
      sold_at: null,
      sold_price_cents: null,
      created_at: "2026-01-01T00:00:00Z",
      updated_at: "2026-01-01T00:00:00Z",
      kit_name: kit.name,
      set_number: kit.set_number,
      total_value_cents: 7810,
      effective_value_cents: 3905,
      effective_paid_cents: 3999,
      paid_source: "recorded",
      value_source: "market",
      value_fetched_at: null,
      value_is_stale: false,
      is_sold: false,
    };
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === "/api/kits/30") return json(kit);
      if (url === "/api/kits/30/copies") return json([copy]);
      if (url === "/api/kits/30/prices") return json(history);
      return json({ error: { code: "not_found", message: "no route" } }, 404);
    });
    vi.stubGlobal("fetch", fetchMock);

    app = mount(KitDetail, { target, props: { id: 30 } });
    flushSync();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();

    const tile = (label: string) =>
      [...target.querySelectorAll("dl > div")].find(
        (el) => el.querySelector("dt")?.textContent?.trim().toLowerCase() === label.toLowerCase(),
      )!;
    const totalTile = tile("Total value");
    const paidTile = tile("Paid");
    expect(totalTile.textContent).toContain("€78.10");
    expect(totalTile.textContent).toContain("-€1.88");
    expect(paidTile.textContent).toContain("€79.98");
    expect(paidTile.textContent).not.toContain("-€1.88");
  });

  it("labels a gift copy with its retail-price cost basis", async () => {
    const copy: Copy = {
      id: 2,
      kit_id: 30,
      condition: "sealed",
      quantity: 1,
      purchase_price_cents: 0,
      purchase_price_recorded: false,
      is_gift: true,
      purchase_date: null,
      value_cents: null,
      storage_location: "",
      notes: "",
      sold_at: null,
      sold_price_cents: null,
      created_at: "2026-01-01T00:00:00Z",
      updated_at: "2026-01-01T00:00:00Z",
      kit_name: kit.name,
      set_number: kit.set_number,
      total_value_cents: 37000,
      effective_value_cents: 37000,
      effective_paid_cents: 39999,
      paid_source: "gift",
      value_source: "market",
      value_fetched_at: null,
      value_is_stale: false,
      is_sold: false,
    };
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === "/api/kits/30") return json(kit);
      if (url === "/api/kits/30/copies") return json([copy]);
      if (url === "/api/kits/30/prices") return json(history);
      return json({ error: { code: "not_found", message: "no route" } }, 404);
    });
    vi.stubGlobal("fetch", fetchMock);

    app = mount(KitDetail, { target, props: { id: 30 } });
    flushSync();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();

    const text = (target.textContent ?? "").replace(/\s+/g, " ");
    expect(text).toContain("gift (retail price €399.99 each)");
    expect(text).not.toContain("paid €399.99");
  });

  it("shows Unknown and 'not quoted' when a fetched snapshot lacks one condition", async () => {
    const partial = {
      ...kit,
      market_new_cents: null,
      history: [
        {
          ...history.history[0],
          unopened_cents: null,
          sealed_sources: [],
          opened_sources: [{ source: "brickowl-api", label: "BrickOwl", cents: 39500 }],
        },
      ],
    };
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === "/api/kits/30") {
        return json({ ...kit, market_new_cents: null, retail_price_cents: 0 });
      }
      if (url === "/api/kits/30/copies") return json([]);
      if (url === "/api/kits/30/prices") return json({ kit_id: 30, set_number: "10305", history: partial.history });
      return json({ error: { code: "not_found", message: "no route" } }, 404);
    });
    vi.stubGlobal("fetch", fetchMock);

    app = mount(KitDetail, { target, props: { id: 30 } });
    flushSync();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();

    const text = (target.textContent ?? "").replace(/\s+/g, " ");
    expect(text).toContain("New Unknown");
    expect(text).toContain("3-day median");
    expect(text).not.toContain("New not quoted");
    expect(text).toContain("BrickOwl €395.00");
    expect(text).toContain("€395.00");
    expect(text).toContain("Retail price —");
    expect(text).not.toContain("Retail price €0.00");
  });
});
