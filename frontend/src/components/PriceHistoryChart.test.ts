import { afterEach, describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import PriceHistoryChart from "./PriceHistoryChart.svelte";
import type { PriceHistoryPoint } from "../lib/types";

const points: PriceHistoryPoint[] = [
  {
    fetched_at: "2026-12-20T16:00:00Z",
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
    fetched_at: "2026-12-19T10:00:00Z",
    intro_cents: 39999,
    unopened_cents: 36200,
    opened_cents: 38700,
    sealed_sources: [{ source: "brickset", label: "Brickset", cents: 36200 }],
    opened_sources: [{ source: "brickset", label: "Brickset", cents: 38700 }],
    market_sources: ["brickset"],
    market_listings: null,
    is_stale: false,
  },
];

let target: HTMLElement;
let app: ReturnType<typeof mount> | null = null;

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
});

describe("PriceHistoryChart", () => {
  it("shows a custom hover overlay instead of SVG title tooltips", () => {
    target = document.createElement("div");
    document.body.appendChild(target);
    app = mount(PriceHistoryChart, { target, props: { points } });
    flushSync();

    expect(target.querySelector("svg title")).toBeNull();
    const hits = target.querySelectorAll<SVGCircleElement>("[data-chart-point]");
    expect(hits.length).toBeGreaterThan(0);

    hits[0].dispatchEvent(new Event("pointerenter"));
    flushSync();
    const tooltip = target.querySelector<HTMLElement>('[role="status"]');
    expect(tooltip).not.toBeNull();
    expect(tooltip!.textContent).toContain("€");
    expect(tooltip!.textContent).toMatch(/\d{2}:\d{2}/);

    hits[0].dispatchEvent(new Event("pointerleave"));
    flushSync();
    expect(target.querySelector('[role="status"]')).toBeNull();
  });
});
