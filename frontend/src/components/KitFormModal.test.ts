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

async function mountForm() {
  app = mount(KitFormModal, {
    target,
    props: { open: true, kit: null, onclose: vi.fn() },
  });
  flushSync();
  await new Promise((resolve) => setTimeout(resolve, 0));
  flushSync();
}

describe("KitFormModal catalog-gated details", () => {
  it("locks catalog fields and unlocks manual entry only when the lookup finds nothing", async () => {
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

    expect(input("#kit-number").readOnly).toBe(false);
    expect(input("#kit-name").readOnly).toBe(true);
    expect(input("#kit-theme").readOnly).toBe(true);
    expect(input("#kit-year").readOnly).toBe(true);
    expect(input("#kit-pieces").readOnly).toBe(true);
    expect(input("#kit-minifigs").readOnly).toBe(true);
    expect(input("#kit-retail").readOnly).toBe(true);
    expect(target.querySelector<HTMLButtonElement>('button[type="submit"]')?.disabled).toBe(true);

    type(input("#kit-number"), "99999");
    button("Fetch details").click();
    flushSync();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();

    expect(target.textContent).toContain("The catalog has no record of that set.");
    expect(target.textContent).toContain("enter them manually below");
    expect(input("#kit-name").readOnly).toBe(false);
    expect(input("#kit-theme").readOnly).toBe(false);
    expect(input("#kit-year").readOnly).toBe(false);
    expect(input("#kit-pieces").readOnly).toBe(false);
    expect(input("#kit-minifigs").readOnly).toBe(false);
    expect(input("#kit-retail").readOnly).toBe(false);
  });

  it("keeps catalog fields locked when Fetch details finds the set", async () => {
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
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();

    expect(target.textContent).toContain("Use these details");
    expect(input("#kit-name").readOnly).toBe(true);

    button("Use these details").click();
    flushSync();

    expect(input("#kit-name").value).toBe("Women of NASA");
    expect(input("#kit-theme").value).toBe("Ideas · NASA");
    expect(input("#kit-year").value).toBe("2017");
    expect(input("#kit-pieces").value).toBe("231");
    expect(input("#kit-minifigs").value).toBe("4");
    expect(input("#kit-retail").value).toBe("24.99");
    expect(input("#kit-name").readOnly).toBe(true);
    expect(input("#kit-theme").readOnly).toBe(true);
    expect(input("#kit-pieces").readOnly).toBe(true);
    expect(input("#kit-retail").readOnly).toBe(true);
    expect(target.textContent).not.toContain("Catalog facts stay locked");
  });
});
