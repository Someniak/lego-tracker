import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import { get } from "svelte/store";
import BulkImportModal from "./BulkImportModal.svelte";
import { kits } from "../lib/stores";

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function catalogSet(number: string, name: string) {
  return {
    kit: {
      set_number: number,
      name,
      theme: "Icons",
      release_year: 2022,
      piece_count: 4514,
      minifig_count: 22,
      retail_price_cents: 39999,
      notes: "",
    },
    suggested_theme: "Icons",
    piece_count: 4514,
    minifig_count: 22,
    from_cache: true,
    suggested_retail_cents: 39999,
    market_value_new_cents: 36200,
    market_value_used_cents: 38700,
    retail_is_estimate: false,
    image_url: null,
    fetched_at: "2026-01-01T00:00:00Z",
  };
}

type Call = { method: string; url: string };

function handleFetch(calls: Call[]) {
  return async (input: RequestInfo | URL, init?: RequestInit): Promise<Response> => {
    const url = String(input);
    const method = (init?.method ?? "GET").toUpperCase();
    calls.push({ method, url });

    if (method === "GET" && url === "/api/catalog/set/10305") {
      return json(catalogSet("10305-1", "Lion Knights' Castle"));
    }
    if (method === "GET" && url === "/api/catalog/set/99999") {
      return json({ error: { code: "set_not_found", message: "That set number is not in the catalog." } }, 404);
    }
    if (method === "POST" && url === "/api/kits") {
      return json({ id: 7, set_number: "10305-1", name: "Lion Knights' Castle" }, 201);
    }
    if (method === "POST" && url === "/api/kits/7/copies") {
      return json({ id: 11, kit_id: 7, quantity: 1 }, 201);
    }
    if (url === "/api/kits") {
      return json([{ id: 7, set_number: "10305-1", name: "Lion Knights' Castle" }]);
    }
    if (url === "/api/stats") return json({});
    if (url === "/api/kits/themes") return json([]);
    return json({ error: { code: "not_found", message: `unexpected ${method} ${url}` } }, 404);
  };
}

let target: HTMLElement;
let app: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  kits.set([]);
  target = document.createElement("div");
  document.body.appendChild(target);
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
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
  vi.unstubAllGlobals();
});

function open(calls: Call[]): void {
  vi.stubGlobal("fetch", handleFetch(calls));
  app = mount(BulkImportModal, {
    target,
    props: { open: true, onclose: () => {} },
  });
  flushSync();
}

function type(value: string): void {
  const box = target.querySelector("textarea");
  if (!box) throw new Error("no textarea");
  box.value = value;
  box.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

function button(label: string): HTMLButtonElement {
  const found = [...target.querySelectorAll("button")].find((b) =>
    (b.textContent ?? "").replace(/\s+/g, " ").trim().startsWith(label),
  );
  if (!found) throw new Error(`no button starting with "${label}"`);
  return found as HTMLButtonElement;
}

async function waitForSummary(text: string) {
  await vi.waitFor(() => {
    expect(target.querySelector("#bulk-summary")?.textContent ?? "").toContain(text);
  });
}

describe("BulkImportModal", () => {
  it("classifies a paste and auto-fetches catalog details before import", async () => {
    const calls: Call[] = [];
    open(calls);
    type("10305, 99999, 10305, oops");

    expect(calls).toEqual([]);
    await waitForSummary("1 set ready");
    const summary = target.querySelector("#bulk-summary")?.textContent ?? "";
    expect(summary).toContain("1 not in the catalog");
    expect(summary).toContain("1 repeated in the list");
    expect(summary).toContain("1 not a set number");
    expect(target.textContent).toContain("Lion Knights' Castle");
    expect(target.textContent).toContain("4,514 pieces");
    expect(calls.map((c) => c.url)).toEqual([
      "/api/catalog/set/10305",
      "/api/catalog/set/99999",
    ]);
    expect(calls.some((c) => c.method === "POST")).toBe(false);
  });

  it("adds one copy per found set without re-fetching the catalog", async () => {
    const calls: Call[] = [];
    open(calls);
    type("10305, 99999");
    await waitForSummary("1 set ready");
    expect(target.querySelector("#bulk-summary")?.textContent).toContain("1 not in the catalog");
    const readsBefore = calls.filter((c) => c.url.includes("/api/catalog/set/")).length;
    expect(readsBefore).toBe(2);

    button("Import 1 set").click();

    await vi.waitFor(() => {
      expect(target.textContent).toContain("1 set added with a copy");
    });
    const text = target.textContent ?? "";
    expect(text).toContain("Added");
    expect(text).toContain("Not in the catalog");
    expect(text).toContain("1 not in the catalog");

    // Preview already read the catalog; saving only writes kit + copy.
    expect(calls.filter((c) => c.url.includes("/api/catalog/set/"))).toHaveLength(2);
    const writes = calls.filter((c) => c.method === "POST");
    expect(writes.map((c) => c.url)).toEqual([
      "/api/kits",
      "/api/kits/7/copies",
    ]);
  });

  it("can import sets without adding any copies", async () => {
    const calls: Call[] = [];
    open(calls);
    type("10305");
    await waitForSummary("1 set ready");

    button("No copies").click();
    flushSync();
    expect(button("No copies").getAttribute("aria-pressed")).toBe("true");
    button("Import 1 set").click();

    await vi.waitFor(() => {
      expect(target.textContent).toContain("1 set added without a copy");
    });
    const writes = calls.filter((c) => c.method === "POST");
    expect(writes.map((c) => c.url)).toEqual(["/api/kits"]);
  });

  it("keeps the results visible after the collection refreshes", async () => {
    const calls: Call[] = [];
    open(calls);
    type("10305");
    await waitForSummary("1 set ready");
    expect(target.textContent).toContain("Lion Knights' Castle");

    button("Import 1 set").click();
    await vi.waitFor(() => {
      expect(target.textContent).toContain("1 set added with a copy");
    });

    expect(get(kits).map((kit) => kit.set_number)).toEqual(["10305-1"]);
    expect(target.querySelectorAll('ul[aria-label="Sets in this import"] > li')).toHaveLength(1);
    expect(target.textContent).toContain("Lion Knights' Castle");
    expect(target.textContent).toContain("Done");
  });
});
