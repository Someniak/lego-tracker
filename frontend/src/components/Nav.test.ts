import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import Nav from "./Nav.svelte";
import { me } from "../lib/stores";
import { path } from "../lib/router";

let target: HTMLElement;
let app: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  me.set({ id: 1, email: "collector@example.com", name: "Collector" });
  path.set("/dashboard");
  target = document.createElement("div");
  document.body.appendChild(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  me.set(null);
  path.set("/");
  target.remove();
});

describe("Nav", () => {
  it("puts Dashboard first in the main navigation", () => {
    app = mount(Nav, { target });
    flushSync();
    const links = [...target.querySelectorAll("nav a")];
    expect(links.map((link) => link.textContent?.trim())).toEqual([
      "Dashboard",
      "Collection",
      "Settings",
    ]);
    expect(links[0].getAttribute("aria-current")).toBe("page");
  });

  it("highlights Settings on its route", () => {
    path.set("/settings");
    app = mount(Nav, { target });
    flushSync();
    const links = [...target.querySelectorAll("nav a")];
    expect(links.map((link) => link.textContent?.trim())).toEqual([
      "Dashboard",
      "Collection",
      "Settings",
    ]);
    expect(links[2].getAttribute("aria-current")).toBe("page");
    expect(links[1].getAttribute("aria-current")).toBeNull();
  });
});
