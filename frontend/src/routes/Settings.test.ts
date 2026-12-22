import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import { get } from "svelte/store";
import Settings from "./Settings.svelte";
import { toast } from "../lib/stores";
import type { Settings as SettingsOut } from "../lib/types";

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function view(overrides: Partial<SettingsOut> = {}): SettingsOut {
  return {
    brickset_api_keys: { configured: true, source: "environment", count: 2 },
    brickset_public_prices: false,
    brickset_public_gap_ms: 3000,
    rebrickable_api_key: { configured: true, source: "app" },
    brickowl_api_key: { configured: false, source: "none" },
    brickowl_country: "BE",
    bricklink_consumer_key: { configured: false, source: "none" },
    bricklink_consumer_secret: { configured: false, source: "none" },
    bricklink_token_value: { configured: true, source: "environment" },
    bricklink_token_secret: { configured: false, source: "none" },
    brickset_api_base_url: null,
    brickset_public_base_url: null,
    rebrickable_api_base_url: null,
    brickowl_api_base_url: null,
    brickowl_public_base_url: null,
    brickowl_fx_url: null,
    bricklink_api_base_url: null,
    image_base_url: null,
    ...overrides,
  };
}

let target: HTMLElement;
let app: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  target = document.createElement("div");
  document.body.appendChild(target);
  toast.set(null);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
  toast.set(null);
  vi.unstubAllGlobals();
});

function input(selector: string): HTMLInputElement {
  const el = target.querySelector<HTMLInputElement>(selector);
  if (!el) throw new Error(`missing input ${selector}`);
  return el;
}

function type(el: HTMLInputElement | HTMLTextAreaElement, value: string) {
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

async function mountSettings(response: SettingsOut = view()) {
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL) => {
      if (String(input) === "/api/settings") return json(response);
      return json({ error: { code: "not_found", message: "no route" } }, 404);
    }),
  );
  app = mount(Settings, { target });
  flushSync();
  await settle();
}

describe("Settings", () => {
  it("shows credential status without ever loading saved secret values into inputs", async () => {
    await mountSettings();
    const text = (target.textContent ?? "").replace(/\s+/g, " ");

    expect(text).toContain("From environment · 2 keys");
    expect(text).toContain("Saved in app");
    expect(text).toContain("Not configured");
    expect(input("#settings-rebrickable-key").value).toBe("");
    expect(input("#settings-brickowl-key").value).toBe("");
    expect(input("#settings-bricklink-consumer-key").value).toBe("");
    expect(input("#settings-bricklink-token-value").value).toBe("");
    expect(
      target.querySelector<HTMLTextAreaElement>("#settings-brickset-keys")!.value,
    ).toBe("");
    expect(input("#settings-rebrickable-key").placeholder).toContain("hidden");
    expect(input("#settings-brickowl-key").placeholder).toBe("Paste the key");
    expect(input("#settings-brickset-gap").value).toBe("3000");
    expect(input("#settings-brickowl-country").value).toBe("BE");
    const endpoint = input("#settings-brickset-api-base-url");
    expect(endpoint.value).toBe("");
    expect(endpoint.placeholder).toBe("https://brickset.com/api/v3.asmx");
  });

  it("omits blank secrets, sends typed secrets, clears inputs and reflects the returned status", async () => {
    const calls: Array<{ url: string; method: string; body?: unknown }> = [];
    const saved = view({
      brickset_public_prices: true,
      brickset_public_gap_ms: 4500,
      rebrickable_api_key: { configured: true, source: "app" },
      brickowl_country: "fr",
      brickowl_api_key: { configured: true, source: "app" },
      bricklink_consumer_secret: { configured: true, source: "app" },
    });
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input);
        const method = (init?.method ?? "GET").toUpperCase();
        calls.push({ url, method, body: init?.body });
        if (url === "/api/settings" && method === "GET") return json(view());
        if (url === "/api/settings" && method === "PUT") return json(saved);
        return json({ error: { code: "not_found", message: "no route" } }, 404);
      }),
    );
    app = mount(Settings, { target });
    flushSync();
    await settle();

    type(input("#settings-rebrickable-key"), "new-rebrick-secret");
    type(input("#settings-brickowl-key"), "new-brickowl-secret");
    type(input("#settings-bricklink-consumer-secret"), "new-consumer-secret");
    type(input("#settings-brickowl-country"), "fr");
    type(input("#settings-brickset-gap"), "4500");
    type(input("#settings-image-base-url"), "  http://127.0.0.1:9001  ");
    // The public-prices checkbox is the first checkbox on the page.
    const publicToggle = target.querySelector<HTMLInputElement>('input[type="checkbox"]')!;
    publicToggle.click();
    flushSync();

    target
      .querySelector("form")!
      .dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    await settle();

    const put = calls.find((call) => call.method === "PUT");
    expect(put).toBeDefined();
    const payload = JSON.parse(String(put!.body));
    expect(payload.rebrickable_api_key).toBe("new-rebrick-secret");
    expect(payload.brickowl_api_key).toBe("new-brickowl-secret");
    expect(payload.bricklink_consumer_secret).toBe("new-consumer-secret");
    expect(payload.brickset_public_prices).toBe(true);
    expect(payload.brickset_public_gap_ms).toBe(4500);
    expect(payload.brickowl_country).toBe("fr");
    expect(payload.image_base_url).toBe("http://127.0.0.1:9001");
    // Blank secret fields are absent, not empty strings.
    for (const key of [
      "brickset_api_keys",
      "bricklink_consumer_key",
      "bricklink_token_value",
      "bricklink_token_secret",
    ]) {
      expect(Object.prototype.hasOwnProperty.call(payload, key)).toBe(false);
    }

    // Inputs are cleared after save and the returned statuses are rendered.
    expect(input("#settings-rebrickable-key").value).toBe("");
    expect(input("#settings-brickowl-key").value).toBe("");
    expect(input("#settings-bricklink-consumer-secret").value).toBe("");
    expect(target.querySelector<HTMLTextAreaElement>("#settings-brickset-keys")!.value).toBe("");
    expect(input("#settings-brickowl-country").value).toBe("fr");
    expect(input("#settings-brickowl-key").placeholder).toContain("hidden");
    expect((target.textContent ?? "").replace(/\s+/g, " ")).not.toContain("new-rebrick-secret");
    expect((target.textContent ?? "").replace(/\s+/g, " ")).not.toContain("new-brickowl-secret");
    expect(get(toast)?.msg).toContain("Providers reloaded");
  });

  it("removes a saved app key through an explicit blank update", async () => {
    const calls: Array<{ url: string; method: string; body?: unknown }> = [];
    const cleared = view({
      rebrickable_api_key: { configured: true, source: "environment" },
      brickowl_country: "BE",
    });
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input);
        const method = (init?.method ?? "GET").toUpperCase();
        calls.push({ url, method, body: init?.body });
        if (url === "/api/settings" && method === "GET") return json(view());
        if (url === "/api/settings" && method === "PUT") return json(cleared);
        return json({ error: { code: "not_found", message: "no route" } }, 404);
      }),
    );
    app = mount(Settings, { target });
    flushSync();
    await settle();

    // Only the app-sourced Rebrickable key shows a remove button.
    button("Remove saved key").click();
    await settle();

    const put = calls.find((call) => call.method === "PUT");
    expect(put).toBeDefined();
    expect(JSON.parse(String(put!.body))).toEqual({ rebrickable_api_key: "" });
    const text = (target.textContent ?? "").replace(/\s+/g, " ");
    expect(text).not.toContain("Saved in app");
    expect(text).toContain("From environment");
    expect(input("#settings-rebrickable-key").placeholder).toContain("hidden");
    expect(get(toast)?.msg).toContain("removed");
  });

  it("shows a retry path when the initial load fails", async () => {
    let fail = true;
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL) => {
        if (String(input) === "/api/settings") {
          if (fail) return json({ error: { code: "internal", message: "Boom." } }, 500);
          return json(view());
        }
        return json({ error: { code: "not_found", message: "no route" } }, 404);
      }),
    );
    app = mount(Settings, { target });
    flushSync();
    await settle();

    expect(target.textContent ?? "").toContain("Boom.");
    fail = false;
    button("Retry").click();
    await settle();
    expect(target.querySelector("#settings-brickset-keys")).not.toBeNull();
  });

  it("renders blank password fields and rejects mismatched new passwords locally", async () => {
    const calls: Array<{ url: string; method: string }> = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input);
        const method = (init?.method ?? "GET").toUpperCase();
        calls.push({ url, method });
        if (url === "/api/settings" && method === "GET") return json(view());
        return json({ error: { code: "not_found", message: "no route" } }, 404);
      }),
    );
    app = mount(Settings, { target });
    flushSync();
    await settle();

    expect(input("#settings-current-password").value).toBe("");
    expect(input("#settings-new-password").value).toBe("");
    expect(input("#settings-confirm-password").value).toBe("");
    expect(input("#settings-new-password").type).toBe("password");

    type(input("#settings-current-password"), "bricks-bricks");
    type(input("#settings-new-password"), "fresh-bricks-456");
    type(input("#settings-confirm-password"), "different-456");
    const passwordForm = target.querySelectorAll("form")[1];
    passwordForm.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    await settle();

    const text = (target.textContent ?? "").replace(/\s+/g, " ");
    expect(text).toContain("The new passwords do not match.");
    expect(calls.some((call) => call.url === "/api/auth/password")).toBe(false);
    expect(get(toast)).toBeNull();
  });

  it("changes the password, clears the fields and flashes success", async () => {
    const calls: Array<{ url: string; method: string; body?: unknown }> = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input);
        const method = (init?.method ?? "GET").toUpperCase();
        calls.push({ url, method, body: init?.body });
        if (url === "/api/settings" && method === "GET") return json(view());
        if (url === "/api/auth/password" && method === "POST") {
          return new Response(null, { status: 204 });
        }
        return json({ error: { code: "not_found", message: "no route" } }, 404);
      }),
    );
    app = mount(Settings, { target });
    flushSync();
    await settle();

    type(input("#settings-current-password"), "bricks-bricks");
    type(input("#settings-new-password"), "fresh-bricks-456");
    type(input("#settings-confirm-password"), "fresh-bricks-456");
    const passwordForm = target.querySelectorAll("form")[1];
    passwordForm.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    await settle();

    const post = calls.find((call) => call.url === "/api/auth/password");
    expect(post).toBeDefined();
    expect(post!.method).toBe("POST");
    expect(JSON.parse(String(post!.body))).toEqual({
      current_password: "bricks-bricks",
      new_password: "fresh-bricks-456",
    });
    expect(input("#settings-current-password").value).toBe("");
    expect(input("#settings-new-password").value).toBe("");
    expect(input("#settings-confirm-password").value).toBe("");
    expect((target.textContent ?? "").replace(/\s+/g, " ")).not.toContain("fresh-bricks-456");
    expect(get(toast)?.msg).toContain("Password changed");
  });

  it("shows the server error when changing the password fails", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input);
        const method = (init?.method ?? "GET").toUpperCase();
        if (url === "/api/settings" && method === "GET") return json(view());
        if (url === "/api/auth/password" && method === "POST") {
          return json(
            {
              error: {
                code: "invalid_current_password",
                message: "That current password does not match.",
              },
            },
            401,
          );
        }
        return json({ error: { code: "not_found", message: "no route" } }, 404);
      }),
    );
    app = mount(Settings, { target });
    flushSync();
    await settle();

    type(input("#settings-current-password"), "wrong-password");
    type(input("#settings-new-password"), "fresh-bricks-456");
    type(input("#settings-confirm-password"), "fresh-bricks-456");
    const passwordForm = target.querySelectorAll("form")[1];
    passwordForm.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    await settle();

    const alert = target.querySelector('[role="alert"]');
    expect(alert?.textContent ?? "").toContain("That current password does not match.");
    expect(input("#settings-current-password").value).toBe("wrong-password");
    expect(get(toast)).toBeNull();
  });
});
