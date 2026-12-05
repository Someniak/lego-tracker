/** Shared app state: the session, the toast channel, and the collection data.
 *
 * The collection (kits, parts, stats) is loaded once and refreshed after every
 * mutation rather than patched in place: totals are computed by the backend, and
 * trying to reproduce them in the client is how a dashboard drifts from its
 * list. One `refresh()` is one round trip.
 */
import { get, writable } from "svelte/store";
import { api } from "./api";
import type { Kit, Part, Stats, User } from "./types";

// ---------------------------------------------------------------- session

export const me = writable<User | null>(null);
export const bootLoaded = writable(false);

/** Set by api.ts on a 401 that means the session is gone. */
export const sessionExpired = writable(false);

/** `null` while open/unknown; a boolean once the server has answered. */
export const registrationOpen = writable<boolean | null>(null);

export async function loadMe(): Promise<User | null> {
  // A session that died mid-run leaves `me` filled; clear it before /me answers
  // so the login form renders instead of an empty logged-in shell.
  if (get(sessionExpired)) {
    me.set(null);
  }
  try {
    const user = await api.get<User>("/me");
    me.set(user);
    return user;
  } catch {
    me.set(null);
    // Only the first-run case matters here: an existing instance answers false.
    const open = await api
      .get<{ open: boolean }>("/auth/registration-open")
      .then((r) => r.open)
      .catch(() => null);
    registrationOpen.set(open);
    return null;
  } finally {
    bootLoaded.set(true);
  }
}

export async function logout(): Promise<void> {
  try {
    await api.post("/auth/logout");
  } finally {
    me.set(null);
    sessionExpired.set(false);
  }
}

// ------------------------------------------------------------------ toast

export const toast = writable<{ kind: "ok" | "err"; msg: string } | null>(null);
let toastTimer: ReturnType<typeof setTimeout> | undefined;

export function flash(msg: string, kind: "ok" | "err" = "ok"): void {
  clearTimeout(toastTimer);
  toast.set({ kind, msg });
  toastTimer = setTimeout(() => toast.set(null), 3500);
}

// ------------------------------------------------------------- collection

export const kits = writable<Kit[]>([]);
export const copies = writable<import("./types").Copy[]>([]);
export const parts = writable<Part[]>([]);
export const stats = writable<Stats | null>(null);
export const themes = writable<string[]>([]);
/** True while a refresh is in flight, so screens can show one spinner. */
export const loading = writable(false);

/**
 * Reload everything the screens render. The three list endpoints and the stats
 * are independent, so they are fetched together.
 *
 * A failure here is reported once through `flash` and the previous data is kept:
 * a stale screen the user can retry from beats blanking the collection.
 */
export async function refresh(): Promise<void> {
  loading.set(true);
  try {
    const [kitList, partList, statOut, themeList] = await Promise.all([
      api.get<Kit[]>("/kits"),
      api.get<Part[]>("/parts"),
      api.get<Stats>("/stats"),
      api.get<string[]>("/kits/themes"),
    ]);
    kits.set(kitList);
    parts.set(partList);
    stats.set(statOut);
    themes.set(themeList);
  } catch (err) {
    flash(err instanceof Error ? err.message : "Could not load the collection.", "err");
  } finally {
    loading.set(false);
  }
}
