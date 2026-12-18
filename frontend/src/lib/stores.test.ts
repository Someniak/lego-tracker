import { afterEach, describe, expect, it, vi } from "vitest";
import { get } from "svelte/store";
import { api } from "./api";
import { loadMe, loading, me, sessionExpired, stats } from "./stores";

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

afterEach(() => {
  vi.unstubAllGlobals();
  me.set(null);
  sessionExpired.set(false);
});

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

describe("loadMe and session expiry", () => {
  it("does not leave sessionExpired set on a fresh logged-out visit", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL) => {
        const url = String(input);
        if (url === "/api/me") {
          return json({ error: { code: "not_authenticated", message: "Log in." } }, 401);
        }
        if (url === "/api/auth/registration-open") return json({ open: true });
        throw new Error(`unexpected ${url}`);
      }),
    );

    expect(await loadMe()).toBeNull();
    expect(get(me)).toBeNull();
    expect(get(sessionExpired)).toBe(false);
  });

  it("still flags a mid-run 401 as an expired session", async () => {
    me.set({ id: 1, email: "collector@lego.local", name: "Collector" });
    vi.stubGlobal(
      "fetch",
      vi.fn(async () =>
        json({ error: { code: "not_authenticated", message: "Log in again." } }, 401),
      ),
    );

    await expect(api.get("/kits")).rejects.toMatchObject({
      code: "not_authenticated",
      status: 401,
    });
    expect(get(sessionExpired)).toBe(true);
    expect(get(me)).toBeNull();
  });
});
