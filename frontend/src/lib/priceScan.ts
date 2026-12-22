/** Whole-collection price rescans: one shared state for the action menu and
 * the Dashboard price panel.
 *
 * A full scan is one catalog fetch per set, spaced out on the server, so it
 * outlives the screen that started it. Keeping the request and its live status
 * here means the **Actions → Update prices** button on Collection and the
 * Current prices panel on Dashboard cannot disagree about whether a scan is
 * running.
 */
import { get, writable } from "svelte/store";
import { ApiError, api, requestWithTimeout } from "./api";
import { rescanSummary } from "./pricing";
import { flash, refresh } from "./stores";
import type { RescanReport, RescanStatus } from "./types";

export type PriceScanState = {
  scanning: boolean;
  status: RescanStatus | null;
  report: RescanReport | null;
  error: string;
};

export const priceScan = writable<PriceScanState>({
  scanning: false,
  status: null,
  report: null,
  error: "",
});

/** Two minutes covers ~300 sets without cutting a full scan off mid-run. */
const RESCAN_TIMEOUT_MS = 120_000;

let statusTimer: ReturnType<typeof setTimeout> | undefined;
let pollGeneration = 0;

async function pollStatus(generation: number) {
  if (generation !== pollGeneration) return;
  try {
    const next = await api.get<RescanStatus>("/pricing/refresh-status");
    if (generation === pollGeneration && next.running) {
      priceScan.update((state) => ({ ...state, status: next }));
    }
  } catch {
    // A transient poll failure must not hide the scan; keep the last state.
  }
  if (generation !== pollGeneration) return;
  statusTimer = setTimeout(() => void pollStatus(generation), 600);
}

export async function rescanAll(): Promise<void> {
  if (get(priceScan).scanning) return;
  pollGeneration += 1;
  const generation = pollGeneration;
  priceScan.set({
    scanning: true,
    status: {
      running: true,
      total: 0,
      completed: 0,
      refreshed: 0,
      unpriced: 0,
      failed: 0,
      current_set: null,
      active_sets: [],
      sources: [],
    },
    report: null,
    error: "",
  });
  void pollStatus(generation);
  try {
    const fresh = await requestWithTimeout<RescanReport>(
      "/pricing/refresh",
      "POST",
      RESCAN_TIMEOUT_MS,
    );
    priceScan.update((state) => ({ ...state, report: fresh, status: null }));
    const clean = fresh.failed.length === 0 && fresh.refused.length === 0;
    flash(rescanSummary(fresh), clean ? "ok" : "err");
  } catch (err) {
    const message = err instanceof ApiError ? err.message : "The price update failed.";
    priceScan.update((state) => ({ ...state, error: message, status: null }));
    flash(message, "err");
  } finally {
    pollGeneration += 1;
    if (statusTimer) {
      clearTimeout(statusTimer);
      statusTimer = undefined;
    }
    priceScan.update((state) => ({ ...state, scanning: false, status: null }));
    await refresh();
  }
}
