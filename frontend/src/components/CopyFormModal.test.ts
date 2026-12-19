import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import CopyFormModal from "./CopyFormModal.svelte";
import type { Kit } from "../lib/types";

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
});
