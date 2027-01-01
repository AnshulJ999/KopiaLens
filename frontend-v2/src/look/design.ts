import { useSyncExternalStore } from "react";

/**
 * Looks that are being compared live by a developer add-on, which writes its choice onto <html> as
 * `data-d-<key>`. Without the add-on every choice is its fallback, which is what ships.
 */
const follow = (changed: () => void) => {
  window.addEventListener("design-change", changed);
  return () => window.removeEventListener("design-change", changed);
};

/** The choice for `key` as it is now, for something that isn't drawn. */
export const designNow = <T extends string>(key: string, fallback: T): T =>
  (document.documentElement.dataset[`d${key[0]?.toUpperCase()}${key.slice(1)}`] ?? fallback) as T;

/** The choice for `key` in camel case ("help" reads `data-d-help`). */
export const useDesign = <T extends string>(key: string, fallback: T): T => useSyncExternalStore(follow, () => designNow(key, fallback));
