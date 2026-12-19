import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import Collection from "./Collection.svelte";
import { kits, stats, themes } from "../lib/stores";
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

let target: HTMLElement;
let app: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  localStorage.clear();
  kits.set([sampleKit]);
  stats.set(null);
  themes.set([]);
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

  it("does not own the price actions or popup anymore", () => {
    mountCollection();
    expect(target.querySelector('[aria-haspopup="menu"]')).toBeNull();
    expect(target.textContent).not.toContain("Update prices");
    expect(target.textContent).not.toContain("View current prices");
  });
});
