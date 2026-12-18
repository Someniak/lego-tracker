/** Fetch wrapper: same-origin, unwraps the `{error:{code,message}}` envelope
 * and turns a 401 into an auth-store signal.
 *
 * Every call in the app goes through here, so there is one place that knows how
 * an error looks. Callers show `err.message`; only `err.code` is for branching.
 */
import { get } from "svelte/store";
import { me, sessionExpired } from "./stores";

export class ApiError extends Error {
  code: string;
  status: number;
  constructor(code: string, message: string, status: number) {
    super(message);
    this.code = code;
    this.status = status;
  }
}

type Options = {
  method?: string;
  body?: unknown;
};

/** AbortSignal.timeout() rejects with a TimeoutError DOMException, while a
 * manual abort uses AbortError; both mean the request ran out of time. */
function isTimeout(err: unknown): boolean {
  const name = (err as Error | undefined)?.name;
  return name === "AbortError" || name === "TimeoutError";
}

/** A 401 on the initial /me probe is just "not logged in", not an expired
 * session. Only flag expiry once the app actually has a session, and clear
 * `me` so App renders the login form with the banner. */
function handleUnauthorized(): void {
  if (get(me) !== null) {
    sessionExpired.set(true);
  }
  me.set(null);
}

async function request<T>(path: string, opts: Options = {}): Promise<T> {
  const method = opts.method ?? "GET";
  const headers: Record<string, string> = {};

  let body: string | undefined;
  if (opts.body !== undefined) {
    headers["Content-Type"] = "application/json";
    body = JSON.stringify(opts.body);
  }

  // A stalled request must not leave a control disabled forever. Abort after
  // 30 s so the caller's `finally` can re-enable the button and show the error.
  const signal =
    typeof AbortSignal !== "undefined" && "timeout" in AbortSignal
      ? AbortSignal.timeout(30_000)
      : undefined;

  let res: Response;
  try {
    res = await fetch(`/api${path}`, { method, headers, body, credentials: "same-origin", signal });
  } catch (err) {
    if (isTimeout(err)) {
      throw new ApiError("timeout", "The server took too long to answer.", 0);
    }
    throw new ApiError("network", "Can't reach the server.", 0);
  }

  if (res.status === 204) return undefined as T;

  const isJson = res.headers.get("content-type")?.includes("application/json");
  const payload = isJson ? await res.json().catch(() => null) : null;

  if (!res.ok) {
    const env = payload?.error;
    // The backend always wraps failures, so the code is available; the fallback
    // covers a proxy answering with something that is not our API at all.
    const code = env?.code ?? "error";
    if (res.status === 401 && code === "not_authenticated") {
      handleUnauthorized();
    }
    throw new ApiError(code, env?.message ?? `Request failed (${res.status}).`, res.status);
  }

  return payload as T;
}

/** Set numbers travel in a URL path, so they must be encoded — a collector can
 * type anything into that field. */
export function encodeSetNumber(setNumber: string): string {
  return encodeURIComponent(setNumber.trim());
}

/**
 * The URL for a set's picture.
 *
 * The number is normalised to the `-1` variant first. Every set image CDN keys
 * on the variant form (`10305-1`), and the bare number 404s on two of the three —
 * so normalising here saves two wasted requests per set and, more importantly,
 * keeps ONE cache row per set instead of two for the same box.
 */
export function setImagePath(setNumber: string): string {
  const trimmed = setNumber.trim();
  const normalised = trimmed.includes("-") ? trimmed : `${trimmed}-1`;
  return `/api/catalog/image/set/${encodeURIComponent(normalised)}`;
}

/**
 * The URL for a part's picture.
 *
 * The key is `part_number:colour name` — a *name*, not an id, because BrickLink
 * and Rebrickable number colours differently and the wrong namespace caches a
 * wrong-coloured picture forever. The backend resolves the name. A space in a
 * colour name is why this is encoded rather than concatenated.
 */
export function partImagePath(partNumber: string, color: string): string {
  return `/api/catalog/image/part/${encodeURIComponent(`${partNumber.trim()}:${color.trim()}`)}`;
}

export const api = {
  get: <T>(p: string) => request<T>(p),
  post: <T>(p: string, body?: unknown) => request<T>(p, { method: "POST", body }),
  patch: <T>(p: string, body?: unknown) => request<T>(p, { method: "PATCH", body }),
  put: <T>(p: string, body?: unknown) => request<T>(p, { method: "PUT", body }),
  del: <T>(p: string) => request<T>(p, { method: "DELETE" }),
};

/**
 * A request that runs to completion on the server and answers once.
 *
 * `request` aborts at 30 s, which is right for a page read and wrong for a price
 * rescan: that is one catalog fetch per set, deliberately spaced out, so sixty
 * sets legitimately take a minute. This variant gives the caller its own budget
 * and leaves the shared timeout alone.
 */
export async function requestWithTimeout<T>(
  path: string,
  method: "POST",
  timeoutMs: number,
): Promise<T> {
  const signal =
    typeof AbortSignal !== "undefined" && "timeout" in AbortSignal
      ? AbortSignal.timeout(timeoutMs)
      : undefined;

  let res: Response;
  try {
    res = await fetch(`/api${path}`, { method, credentials: "same-origin", signal });
  } catch (err) {
    if (isTimeout(err)) {
      throw new ApiError("timeout", "The rescan took too long to answer.", 0);
    }
    throw new ApiError("network", "Can't reach the server.", 0);
  }

  const isJson = res.headers.get("content-type")?.includes("application/json");
  const payload = isJson ? await res.json().catch(() => null) : null;

  if (!res.ok) {
    const env = payload?.error;
    const code = env?.code ?? "error";
    if (res.status === 401 && code === "not_authenticated") {
      handleUnauthorized();
    }
    throw new ApiError(code, env?.message ?? `Request failed (${res.status}).`, res.status);
  }

  return payload as T;
}
