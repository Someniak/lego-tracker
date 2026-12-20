import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import CopyFormModal from "./CopyFormModal.svelte";
import type { Kit } from "../lib/types";

function json(body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status: 200,
    headers: { "content-type": "application/json" },
  });
}

const kit: Kit = {
  id: 1,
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
  owned_count: 1,
  owned_pieces: 4514,
  owned_value_cents: 39999,
  spent_cents: 30000,
  paid_known: true,
  condition: "complete",
  conditions: [{ condition: "complete", copies: 1 }],
  market_new_cents: 50000,
  market_used_cents: 45000,
  market_fetched_at: "2026-12-01T00:00:00Z",
  market_is_stale: false,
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

describe("CopyFormModal", () => {
  it("does not ask for Worth now — worth comes from market scans later", () => {
    app = mount(CopyFormModal, {
      target,
      props: { open: true, kit, copy: null, onclose: vi.fn() },
    });
    flushSync();

    expect(target.querySelector("#copy-qty")).not.toBeNull();
    expect(target.querySelector("#copy-paid")).not.toBeNull();
    expect(target.querySelector("#copy-value")).toBeNull();
    expect(target.textContent).not.toContain("Worth now");
    expect(
      [...target.querySelectorAll<HTMLButtonElement>("button")].find(
        (b) => b.textContent?.trim() === "Sealed",
      )?.getAttribute("aria-pressed"),
    ).toBe("true");
  });

  it("saves a gift copy with the gift flag and no purchase price", async () => {
    const calls: Array<{ url: string; method: string; body?: unknown }> = [];
    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = (init?.method ?? "GET").toUpperCase();
      calls.push({ url, method, body: init?.body });
      if (method === "POST" && url === "/api/kits/1/copies") return json({ id: 9 });
      if (url === "/api/kits") return json([]);
      if (url === "/api/stats") return json({});
      if (url === "/api/kits/themes") return json([]);
      return json({ error: { code: "not_found", message: "no route" } });
    });
    vi.stubGlobal("fetch", fetchMock);
    const onclose = vi.fn();
    app = mount(CopyFormModal, {
      target,
      props: { open: true, kit, copy: null, onclose },
    });
    flushSync();

    const paid = target.querySelector<HTMLInputElement>("#copy-paid")!;
    paid.value = "12.50";
    paid.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();

    const gift = target.querySelector<HTMLInputElement>('input[type="checkbox"]')!;
    gift.click();
    flushSync();
    expect(gift.checked).toBe(true);
    expect(paid.disabled).toBe(true);
    expect(target.textContent).toContain("Received as a gift");
    expect(target.textContent).toContain("€399.99");

    target
      .querySelector("form")!
      .dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();

    const post = calls.find(
      (call) => call.url === "/api/kits/1/copies" && call.method === "POST",
    );
    expect(post).toBeDefined();
    const payload = JSON.parse(String(post!.body));
    expect(payload.is_gift).toBe(true);
    expect(payload.purchase_price_cents).toBeNull();
    expect(onclose).toHaveBeenCalled();
  });
});
