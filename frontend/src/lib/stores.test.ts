import { describe, expect, it } from "vitest";
import { get } from "svelte/store";
import { loading, stats } from "./stores";

// A Svelte store is an object, so `{#if someStore}` is ALWAYS true — it is the
// mistake that reads as "the screen is stuck on Loading…" in the browser while
// `svelte-check` and the unit tests stay green. These assertions pin the shape
// that makes the correct usage (`$store` / `get(store)`) obvious.
describe("store usage", () => {
  it("a store itself is not a boolean, so it must be read through $ or get()", () => {
    expect(typeof loading).toBe("object");
    expect(loading).not.toBe(false);
    // The value is what a template has to test.
    expect(typeof get(loading)).toBe("boolean");
  });

  it("stats starts empty rather than in a placeholder shape", () => {
    expect(get(stats)).toBeNull();
  });
});
