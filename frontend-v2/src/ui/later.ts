import { lazy } from "react";

const parts: (() => Promise<unknown>)[] = [];

/**
 * A component in a file of its own, so the app starts without it:
 * `const Settings = later(() => import("./Settings").then((m) => ({ default: m.Settings })))`.
 * It is fetched once the first page stands, or when it is opened before that. Drawn inside a Suspense.
 */
export const later: typeof lazy = (load) => {
  parts.push(load);
  return lazy(load);
};

const SOON = 200;
/** Safari has no requestIdleCallback. */
export const whenIdle = (run: () => void): unknown => ("requestIdleCallback" in window ? requestIdleCallback(run, { timeout: 5000 }) : setTimeout(run, SOON));

/** Fetches those parts one after another, while nothing else is going on. */
export function fetchParts(): void {
  const load = parts.shift();
  // One that fails is asked for again when it is opened.
  if (load) whenIdle(() => void load().catch(() => undefined).then(fetchParts));
}
