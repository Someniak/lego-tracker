import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import CatalogLookup from "./CatalogLookup.svelte";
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

async function settle() {
  await new Promise((resolve) => setTimeout(resolve, 0));
  flushSync();
}

describe("CatalogLookup refresh", () => {
  it("requests a real refresh with POST rather than a side-effecting GET", async () => {
    const calls: Array<{ method: string; url: string }> = [];
    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = (init?.method ?? "GET").toUpperCase();
      calls.push({ method, url });
      if (url === "/api/catalog/set/21312" && method === "GET") return json(catalogSet);
      if (url === "/api/catalog/set/21312/refresh" && method === "POST") return json(catalogSet);
      return json({ error: { code: "not_found", message: `unexpected ${method} ${url}` } }, 404);
    });
    vi.stubGlobal("fetch", fetchMock);

    app = mount(CatalogLookup, {
      target,
      props: {
        setNumber: "21312",
        onapply: vi.fn(),
      },
    });
    flushSync();
    const button = [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) =>
      (b.textContent ?? "").includes("Fetch details"),
    );
    expect(button).toBeTruthy();
    button!.click();
    flushSync();
    await settle();

    const refresh = [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) =>
      (b.textContent ?? "").includes("Refresh"),
    );
    expect(refresh).toBeTruthy();
    refresh!.click();
    flushSync();
    await settle();

    expect(calls).toContainEqual({ method: "GET", url: "/api/catalog/set/21312" });
    expect(calls).toContainEqual({ method: "POST", url: "/api/catalog/set/21312/refresh" });
    expect(calls.some((call) => call.url.includes("refresh=true"))).toBe(false);
  });
});
