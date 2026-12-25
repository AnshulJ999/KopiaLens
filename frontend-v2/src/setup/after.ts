const KEY = "kl-after-setup";

/** What the app does once, after the reload that ends setup. The name is the classic page's. */
export function leaveAfterSetup(what: "tour" | "new-backup"): void {
  try { sessionStorage.setItem(KEY, what); } catch { /* storage is blocked: the app just opens */ }
}
export function takeAfterSetup(): string | null {
  try {
    const what = sessionStorage.getItem(KEY);
    sessionStorage.removeItem(KEY);
    return what;
  } catch { return null; }
}
