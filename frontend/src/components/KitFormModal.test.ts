import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import KitFormModal from "./KitFormModal.svelte";
import type { CatalogSet } from "../lib/types";

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

const catalogSet: CatalogSet = {
  kit: {
    set_number: "21312-1",
    name: "Women of NASA",
    theme: "Ideas · NASA",
    release_year: 2017,
    piece_count: 231,
    minifig_count: 4,
    retail_price_cents: 2499,
    notes: "",
  },
  suggested_theme: "Ideas · NASA",
  piece_count: 231,
  minifig_count: 4,
  from_cache: false,
  suggested_retail_cents: 2499,
  market_value_new_cents: null,
  market_value_used_cents: null,
  retail_is_estimate: false,
  image_url: null,
  fetched_at: "2026-12-19T10:00:00+00:00",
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

function input(selector: string): HTMLInputElement {
  const el = target.querySelector<HTMLInputElement>(selector);
  if (!el) throw new Error(`missing input ${selector}`);
  return el;
}

function type(el: HTMLInputElement, value: string) {
  el.value = value;
  el.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

function button(label: string): HTMLButtonElement {
  const found = [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) =>
    (b.textContent ?? "").includes(label),
  );
  if (!found) throw new Error(`missing button ${label}`);
  return found;
}

async function settle() {
  await new Promise((resolve) => setTimeout(resolve, 0));
  flushSync();
}

async function mountForm() {
  app = mount(KitFormModal, {
    target,
    props: { open: true, kit: null, onclose: vi.fn() },
  });
  flushSync();
  await settle();
}

describe("KitFormModal lookup-first wizard", () => {
  it("starts with only set number and Fetch details; a failed lookup unlocks manual details and step 2 offers Add a copy now", async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === "/api/catalog/status") return json({ configured: true });
      if (url.startsWith("/api/catalog/set/")) {
        return json({ error: { code: "set_not_found", message: "The catalog has no record of that set." } }, 404);
      }
      return json({ error: { code: "not_found", message: "no route" } }, 404);
    });
    vi.stubGlobal("fetch", fetchMock);
    await mountForm();

    expect(target.querySelector('[aria-current="step"]')?.textContent).toContain("Find set");
    expect(input("#kit-number").readOnly).toBe(false);
    expect(target.querySelector<HTMLInputElement>('input[type="checkbox"]')).toBeNull();
    expect(target.textContent).not.toContain("Add a copy now");
    expect(target.querySelector("#kit-name")).toBeNull();
    expect(target.querySelector("#kit-theme")).toBeNull();
    expect(target.querySelector("#kit-pieces")).toBeNull();
    expect(target.querySelector('button[type="submit"]')).toBeNull();
    expect(target.textContent).not.toContain("Catalog facts stay locked");

    type(input("#kit-number"), "99999");
    button("Fetch details").click();
    flushSync();
    await settle();

    expect(target.textContent).toContain("The catalog has no record of that set.");
    expect(button("Enter details manually")).not.toBeNull();

    button("Enter details manually").click();
    flushSync();

    expect(target.querySelector('[aria-current="step"]')?.textContent).toContain("Details");
    expect(target.textContent).toContain("enter them manually below");
    expect(target.textContent).toContain("Add a copy now");
    expect(target.querySelector<HTMLInputElement>('input[type="checkbox"]')).not.toBeNull();
    expect(target.querySelector("#kit-copy-qty")).toBeNull();
    expect(input("#kit-name").readOnly).toBe(false);
    expect(input("#kit-theme").readOnly).toBe(false);
    expect(input("#kit-year").readOnly).toBe(false);
    expect(input("#kit-pieces").readOnly).toBe(false);
    expect(input("#kit-minifigs").readOnly).toBe(false);
    expect(input("#kit-retail").readOnly).toBe(false);
    expect(target.querySelector('button[type="submit"]')).not.toBeNull();
    expect(button("Back")).not.toBeNull();
  });

  it("Enter in the set-number field triggers Fetch details without submitting the form", async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === "/api/catalog/status") return json({ configured: true });
      if (url.startsWith("/api/catalog/set/")) {
        return json({ error: { code: "set_not_found", message: "The catalog has no record of that set." } }, 404);
      }
      return json({ error: { code: "not_found", message: "no route" } }, 404);
    });
    vi.stubGlobal("fetch", fetchMock);
    await mountForm();

    const number = input("#kit-number");
    type(number, "99999");
    number.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    flushSync();
    await settle();

    expect(fetchMock.mock.calls.some(([u]) => String(u).includes("/api/catalog/set/99999"))).toBe(true);
    expect(target.textContent).toContain("The catalog has no record of that set.");
    expect(target.textContent).not.toContain("A name is required");
  });

  it("uses the same compact search row and details section styling when editing", async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === "/api/catalog/status") return json({ configured: true });
      return json({ error: { code: "not_found", message: "no route" } }, 404);
    });
    vi.stubGlobal("fetch", fetchMock);
    const editKit = {
      id: 7,
      set_number: "224-1",
      name: "Curved Bricks",
      theme: "System · Supplemental",
      release_year: 1956,
      piece_count: 14,
      minifig_count: 22,
      retail_price_cents: 0,
      notes: "",
      created_at: "2026-01-01T00:00:00Z",
      updated_at: "2026-01-01T00:00:00Z",
      owned_count: 1,
      owned_pieces: 14,
      owned_value_cents: 0,
      spent_cents: 0,
      paid_known: true,
      condition: "complete",
      conditions: [{ condition: "complete", copies: 1 }],
      market_new_cents: null,
      market_used_cents: null,
      market_fetched_at: null,
      market_is_stale: false,
    };
    app = mount(KitFormModal, {
      target,
      props: { open: true, kit: editKit, onclose: vi.fn() },
    });
    flushSync();
    await settle();

    expect(target.querySelector('[role="dialog"]')?.className).toContain("max-w-md");
    expect(target.querySelector(".border-dashed")).toBeNull();
    const fetch = button("Fetch details");
    expect(fetch.className).toContain("btn-primary");
    expect(input("#kit-number").value).toBe("224-1");
    expect(input("#kit-number").className).toContain("pl-9");
    expect(input("#kit-name").value).toBe("Curved Bricks");
    expect(input("#kit-name").readOnly).toBe(false);
    expect(input("#kit-theme").readOnly).toBe(false);
  });

  it("refreshes the saved kit's price automatically", async () => {
    const calls: Array<{ method: string; url: string }> = [];
    const created = {
      id: 42,
      ...catalogSet.kit,
      created_at: "2026-01-01T00:00:00Z",
      updated_at: "2026-01-01T00:00:00Z",
      owned_count: 0,
      owned_pieces: 0,
      owned_value_cents: 0,
      spent_cents: 0,
      paid_known: false,
      condition: "",
      conditions: [],
      market_new_cents: null,
      market_used_cents: null,
      market_fetched_at: null,
      market_is_stale: false,
    };
    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = (init?.method ?? "GET").toUpperCase();
      calls.push({ method, url });
      if (url === "/api/catalog/status") return json({ configured: true });
      if (url.startsWith("/api/catalog/set/")) return json(catalogSet);
      if (method === "POST" && url === "/api/kits") return json(created, 201);
      if (method === "POST" && url === "/api/pricing/21312-1/refresh") return json({});
      if (url === "/api/kits") return json([]);
      if (url === "/api/stats") return json({});
      if (url === "/api/kits/themes") return json([]);
      return json({ error: { code: "not_found", message: `unexpected ${method} ${url}` } }, 404);
    });
    vi.stubGlobal("fetch", fetchMock);
    await mountForm();

    type(input("#kit-number"), "21312");
    button("Fetch details").click();
    flushSync();
    await settle();
    button("Use these details").click();
    flushSync();

    const submit = target.querySelector<HTMLButtonElement>('button[type="submit"]');
    expect(submit).not.toBeNull();
    submit!.click();
    await vi.waitFor(() => {
      expect(calls.some((call) => call.url === "/api/pricing/21312-1/refresh")).toBe(true);
    });
    const writes = calls.filter((call) => call.method === "POST").map((call) => call.url);
    expect(writes).toEqual([
      "/api/kits",
      "/api/pricing/21312-1/refresh",
    ]);
  });

  it("keeps catalog fields locked after Fetch details finds the set and supports adding a copy", async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === "/api/catalog/status") return json({ configured: true });
      if (url.startsWith("/api/catalog/set/")) return json(catalogSet);
      return json({ error: { code: "not_found", message: "no route" } }, 404);
    });
    vi.stubGlobal("fetch", fetchMock);
    await mountForm();

    type(input("#kit-number"), "21312");
    button("Fetch details").click();
    flushSync();
    await settle();

    expect(target.textContent).toContain("Use these details");
    expect(target.querySelector("#kit-name")).toBeNull();

    button("Use these details").click();
    flushSync();

    expect(target.querySelector('[aria-current="step"]')?.textContent).toContain("Details");
    expect(target.querySelector("#kit-name")).toBeNull();
    expect(target.querySelector("#kit-theme")).toBeNull();
    expect(target.querySelector("#kit-pieces")).toBeNull();
    const flat = (target.textContent ?? "").replace(/\s+/g, " ");
    expect(flat).toContain("21312-1 · Women of NASA");
    expect(flat).toContain("Ideas · NASA · 2017");
    expect(flat).toContain("231 pieces");
    expect(flat).toContain("4 minifigs");
    expect(flat).toContain("Retail price €24.99");
    expect(target.querySelector("#kit-notes")).not.toBeNull();
    expect(flat).not.toContain("Use these details");
    expect(flat).not.toContain("Refresh");
    expect(target.textContent).not.toContain("Catalog facts stay locked");
    expect(target.querySelector<HTMLButtonElement>('button[type="submit"]')?.disabled).toBe(false);

    const addCopy = target.querySelector<HTMLInputElement>('input[type="checkbox"]');
    expect(addCopy).not.toBeNull();
    expect(target.querySelector("#kit-copy-qty")).toBeNull();
    addCopy!.click();
    flushSync();
    expect(target.querySelector("#kit-copy-qty")).not.toBeNull();
    expect(button("Sealed").getAttribute("aria-pressed")).toBe("true");
    expect(button("Complete").getAttribute("aria-pressed")).toBe("false");
    button("More copy details").click();
    flushSync();
    expect(target.querySelector("#kit-copy-worth")).toBeNull();
    expect(target.querySelector("#kit-copy-date")).not.toBeNull();
  });
});
