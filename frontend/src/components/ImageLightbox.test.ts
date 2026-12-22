import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { get } from "svelte/store";
import { flushSync, mount, unmount } from "svelte";
import SetThumb from "./SetThumb.svelte";
import ImageLightbox from "./ImageLightbox.svelte";
import { lightbox } from "../lib/stores";

let target: HTMLElement;
let thumbTarget: HTMLElement;
let app: ReturnType<typeof mount> | null = null;
let lightboxApp: ReturnType<typeof mount> | null = null;

beforeEach(() => {
  lightbox.set(null);
  target = document.createElement("div");
  thumbTarget = document.createElement("div");
  document.body.append(target, thumbTarget);
});

afterEach(() => {
  if (app) unmount(app);
  if (lightboxApp) unmount(lightboxApp);
  app = null;
  lightboxApp = null;
  lightbox.set(null);
  target.remove();
  thumbTarget.remove();
});

describe("image lightbox", () => {
  it("opens from a set picture, closes when the enlarged image is clicked, and restores focus", () => {
    app = mount(SetThumb, {
      target: thumbTarget,
      props: { setNumber: "10305", name: "Lion Knights' Castle" },
    });
    lightboxApp = mount(ImageLightbox, { target });
    flushSync();

    const thumb = thumbTarget.querySelector<HTMLElement>('[role="button"]');
    expect(thumb).not.toBeNull();
    expect(thumb!.getAttribute("aria-haspopup")).toBe("dialog");
    expect(thumb!.querySelector("img")?.getAttribute("alt")).toBe("Lion Knights' Castle");
    thumb!.click();
    flushSync();

    expect(get(lightbox)?.src).toBe("/api/catalog/image/set/10305-1");
    const dialog = target.querySelector<HTMLElement>('[role="dialog"][aria-label="Image preview"]');
    expect(dialog).not.toBeNull();
    const enlarged = dialog!.querySelector<HTMLImageElement>("img");
    expect(enlarged?.getAttribute("alt")).toBe("Lion Knights' Castle");

    enlarged!.click();
    flushSync();
    expect(get(lightbox)).toBeNull();
    expect(target.querySelector('[role="dialog"]')).toBeNull();
    expect(document.activeElement).toBe(thumb);
  });

  it("closes on Escape and backdrop clicks", () => {
    lightboxApp = mount(ImageLightbox, { target });
    flushSync();
    lightbox.set({ src: "/api/catalog/image/set/10305-1", alt: "Castle", returnTo: null });
    flushSync();

    const dialog = target.querySelector<HTMLElement>('[role="dialog"][aria-label="Image preview"]');
    expect(dialog).not.toBeNull();
    dialog!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    flushSync();
    expect(get(lightbox)).toBeNull();

    lightbox.set({ src: "/api/catalog/image/set/10305-1", alt: "Castle", returnTo: null });
    flushSync();
    target.querySelector<HTMLElement>('[role="dialog"]')!.click();
    flushSync();
    expect(get(lightbox)).toBeNull();
  });
});
