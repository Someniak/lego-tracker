/** Tiny history-API router. Components read `path`; `navigate` pushes state
 * without a full reload. Enough for this app's few screens, and no dependency.
 */
import { writable } from "svelte/store";

export const path = writable<string>(window.location.pathname);

export function navigate(to: string, replace = false): void {
  if (to === window.location.pathname) return;
  if (replace) window.history.replaceState({}, "", to);
  else window.history.pushState({}, "", to);
  path.set(to);
}

// Back/forward buttons.
window.addEventListener("popstate", () => path.set(window.location.pathname));

/** Svelte action: intercept same-origin `<a data-link>` clicks for SPA nav. */
export function link(node: HTMLAnchorElement) {
  const onClick = (e: MouseEvent) => {
    if (e.metaKey || e.ctrlKey || e.shiftKey || e.button !== 0) return;
    const href = node.getAttribute("href");
    if (!href || !href.startsWith("/")) return;
    e.preventDefault();
    navigate(href);
  };
  node.addEventListener("click", onClick);
  return { destroy: () => node.removeEventListener("click", onClick) };
}

/** Match a single dynamic segment, e.g. matchParam("/kit/:id", "/kit/42"). */
export function matchParam(pattern: string, actual: string): string | null {
  const p = pattern.split("/");
  const a = actual.split("/");
  if (p.length !== a.length) return null;
  let param: string | null = null;
  for (let i = 0; i < p.length; i++) {
    if (p[i].startsWith(":")) param = a[i];
    else if (p[i] !== a[i]) return null;
  }
  return param;
}
