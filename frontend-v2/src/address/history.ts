import { createBrowserHistory, createMemoryHistory, type RouterHistory } from "@tanstack/react-router";
import { boot, isWebDemo } from "@/boot";

/** The web demo is a static site, so an address other than its own page would find nothing there. */
export const addressFollows = boot.addresses && !isWebDemo;

const KEPT = "kl-place";

function kept(): string | null {
  try {
    return sessionStorage.getItem(KEPT);
  } catch {
    return null; // storage is blocked: a refresh starts at the first tab
  }
}

/**
 * With addresses on, the browser's own history. Off, the address stays as it is: the place is kept
 * in memory, and in this browser tab's storage so a refresh still opens where the user was.
 */
export function createHistory(): RouterHistory {
  if (addressFollows) return createBrowserHistory();
  const history = createMemoryHistory({ initialEntries: [kept() ?? `/${location.search}`] });
  history.subscribe(() => {
    try {
      sessionStorage.setItem(KEPT, history.location.href);
    } catch { /* storage is blocked */ }
  });
  return history;
}
