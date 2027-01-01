import { appUrl, currentPath } from "@/boot";
import { emitApiEvent } from "./events";
import type { Answer, Body, Method } from "./schema";

/** Every request of the app goes through here. */
export class ApiError extends Error {
  readonly status: number;
  readonly data: Record<string, unknown>;
  /** The app already shows this one (sign-in, unlock box, top notice): a view adds no error of its own. */
  readonly shown: boolean;

  constructor(message: string, status: number, data: Record<string, unknown>, shown = false) {
    super(message);
    this.name = "ApiError";
    this.status = status;
    this.data = data;
    this.shown = shown;
  }

  /** KopiaLens itself didn't answer: it is restarting, or the connection is gone. */
  get unreachable(): boolean {
    return this.status === 0;
  }
}

export const isAbort = (error: unknown): boolean => error instanceof DOMException && error.name === "AbortError";

type QueryValue = string | number | boolean | null | undefined;

export interface RequestOptions {
  /** Values for the `{name}` parts of the path. */
  path?: Record<string, string | number>;
  query?: Record<string, QueryValue | QueryValue[]>;
  /** Leaving a view aborts its requests, and the server then stops working on them. */
  signal?: AbortSignal | undefined;
}

function address(route: string, { path, query }: RequestOptions): string {
  const filled = route.replace(/\{(\w+)\}/g, (_, name: string) => encodeURIComponent(String(path?.[name] ?? "")));
  const search = new URLSearchParams();
  for (const [name, value] of Object.entries(query ?? {})) {
    for (const v of Array.isArray(value) ? value : [value]) {
      if (v !== undefined && v !== null) search.append(name, String(v));
    }
  }
  const tail = search.toString();
  return appUrl(filled) + (tail ? `?${tail}` : "");
}

let leaving = false;

/** Signing in again comes back to the page that is open now. */
function goToSignIn(login: string): void {
  if (leaving) return;
  leaving = true;
  location.href = `${appUrl(login)}?next=${encodeURIComponent(currentPath())}`;
}

const text = (value: unknown): string => (typeof value === "string" ? value : "");

/** Tells the app about answers that concern all of it; true when that is where the user sees them. */
function announce(res: Response, data: Record<string, unknown>): boolean {
  if (res.status === 401 && data.login) {
    goToSignIn(text(data.login));
    return true;
  }
  if (res.status === 423 && data.locked) {
    emitApiEvent({ type: "locked" });
    return true;
  }
  if (res.status === 403 && data.setup_code) {
    emitApiEvent({ type: "setup-code" });
    return true;
  }
  // A repository without an index yet: the banner above the page says so, with the way to start it.
  if (res.status === 503 && data.reason === "not indexed") return true;
  if (res.status === 503 && data.listing_failed) {
    emitApiEvent({ type: "listing-failed", repo: text(data.repo), name: text(data.name), reason: text(data.reason) });
    return true;
  }
  if (res.status === 403 && res.headers.get("X-KopiaLens-Pro")) emitApiEvent({ type: "licence-refused" });
  return false;
}

async function request(method: Method, route: string, options: RequestOptions, init: RequestInit = {}): Promise<unknown> {
  let res: Response;
  let body: string;
  try {
    res = await fetch(address(route, options), { ...init, method: method.toUpperCase(), signal: options.signal ?? null });
    body = await res.text();
  } catch (error) {
    if (isAbort(error)) throw error;
    throw new ApiError("KopiaLens didn't answer.", 0, {});
  }
  let data: unknown = {};
  try {
    data = body ? JSON.parse(body) : {};
  } catch { /* a plain-text answer: its text is the message below */ }
  if (res.ok) return data;
  const details = (typeof data === "object" && data !== null ? data : {}) as Record<string, unknown>;
  const message = text(details.detail) || text(details.error) || body || res.statusText;
  throw new ApiError(message, res.status, details, announce(res, details));
}

const json = (body: unknown): RequestInit => (body === undefined ? {} : {
  headers: { "Content-Type": "application/json" },
  body: JSON.stringify(body),
});

let unasked = false;

/** What `run` asks for right away goes behind everything a click asks for, as the fills do. */
export function inBackground<T>(run: () => T): T {
  const before = unasked;
  unasked = true;
  try {
    return run();
  } finally {
    unasked = before;
  }
}

export const api = {
  get: <P extends string>(route: P, options: RequestOptions = {}): Promise<Answer<P, "get">> =>
    (unasked ? api.fill.get(route, options) : request("get", route, options) as Promise<Answer<P, "get">>),
  post: <P extends string>(route: P, body?: Body<P, "post">, options: RequestOptions = {}): Promise<Answer<P, "post">> =>
    (unasked ? api.fill.post(route, body as Body<P, "post">, options) : request("post", route, options, json(body)) as Promise<Answer<P, "post">>),
  put: <P extends string>(route: P, body?: Body<P, "put">, options: RequestOptions = {}) =>
    request("put", route, options, json(body)) as Promise<Answer<P, "put">>,
  patch: <P extends string>(route: P, body?: Body<P, "patch">, options: RequestOptions = {}) =>
    request("patch", route, options, json(body)) as Promise<Answer<P, "patch">>,
  delete: <P extends string>(route: P, options: RequestOptions = {}) =>
    request("delete", route, options) as Promise<Answer<P, "delete">>,

  /** Values worked out in the background for rows already on screen. */
  fill: {
    get: <P extends string>(route: P, options: RequestOptions = {}) =>
      queued(options.signal, () => request("get", route, options, FILL)) as Promise<Answer<P, "get">>,
    post: <P extends string>(route: P, body: Body<P, "post">, options: RequestOptions = {}) =>
      queued(options.signal, () => {
        const init = json(body);
        return request("post", route, options, { ...init, ...FILL, headers: { ...init.headers, ...FILL.headers } });
      }) as Promise<Answer<P, "post">>,
  },
};

/** Sends a file as it is. */
export const importFile = (route: string, file: File): Promise<unknown> => request("post", route, {}, { headers: { "Content-Type": "application/zip" }, body: file });

// The server runs marked requests behind everything a click asks for.
const FILL = { headers: { "X-KopiaLens-Fill": "1" }, priority: "low" } satisfies RequestInit;

// Browsers open six connections per site. Two for fills leaves a click a free one, and a fill still
// waiting when its view is left is dropped without being sent.
const FILLS_AT_ONCE = 2;
let filling = 0;
const waiting: (() => void)[] = [];

function queued(signal: AbortSignal | undefined, run: () => Promise<unknown>): Promise<unknown> {
  return new Promise((resolve, reject) => {
    const left = () => reject(new DOMException("The view was left", "AbortError"));
    const start = () => {
      if (signal?.aborted) return left();
      filling++;
      run().then(resolve, reject).finally(() => {
        filling--;
        waiting.shift()?.();
      });
    };
    if (signal?.aborted) return left();
    if (filling < FILLS_AT_ONCE) return start();
    waiting.push(start);
    signal?.addEventListener("abort", () => {
      const at = waiting.indexOf(start);
      if (at >= 0) {
        waiting.splice(at, 1);
        left();
      }
    }, { once: true });
  });
}
