import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import Collection from "./Collection.svelte";
import { kits, parts, stats, themes } from "../lib/stores";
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
  condition: "sealed",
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
  parts.set([]);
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
    expect(target.querySelector("ul")).toBeNull();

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
    expect(text).toContain("2 boxes");
    expect(text).toContain("Sealed");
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

  it("keeps price actions in the Actions menu", () => {
    mountCollection();
    const actions = target.querySelector<HTMLButtonElement>('button[aria-haspopup="menu"]');
    expect(actions).not.toBeNull();
    expect(actions!.getAttribute("aria-expanded")).toBe("false");

    actions!.click();
    flushSync();
    expect(actions!.getAttribute("aria-expanded")).toBe("true");
    const menu = target.querySelector('[role="menu"]');
    expect(menu).not.toBeNull();
    expect(menu!.textContent).toContain("View current prices");
    expect(menu!.textContent).toContain("Update prices");

    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    flushSync();
    expect(target.querySelector('[role="menu"]')).toBeNull();
  });
});
