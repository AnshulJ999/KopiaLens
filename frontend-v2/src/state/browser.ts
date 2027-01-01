/**
 * What only matters to this browser and may be lost at any time: which finished jobs were looked at,
 * how a log is shown. Anything the user would miss is a preference and goes through state/prefs. The
 * names are the classic page's, so both pages agree while both exist.
 */
type Kept = {
  /** Unsaved changes to policies (panels/policy/drafts.ts). Somebody may miss these, but they were never saved. */
  "kl-policy-drafts": Record<string, unknown>;
  "kl-jobseen": string[]; "kl-jobmode": "clean" | "raw"; "kl-indexmode": "clean" | "raw"; "kl-diffmode": "changes" | "full"; "kl-pol-rail": string; "kl-kopia-newer-seen": string; "kl-update-offered": string;
  /** The tab that was open last, for people who want to start where they left off. */
  "kl-last-tab": string;
  /** The version of a newer data folder whose notice was put away. */
  "kl-newer-data-seen": string;
  /** Somebody put off setting up the lists of the drives. */
  "kl-drives-later": string;
  [zoomOfAWindow: `kl-zoom-${string}`]: string;
};

export function recall<Name extends keyof Kept>(name: Name, fallback: Kept[Name]): Kept[Name] {
  try {
    const text = localStorage.getItem(name);
    if (text === null) return fallback;
    return (typeof fallback === "string" ? text : JSON.parse(text)) as Kept[Name];
  } catch {
    return fallback;
  }
}

export function remember<Name extends keyof Kept>(name: Name, value: Kept[Name]): void {
  try {
    localStorage.setItem(name, typeof value === "string" ? value : JSON.stringify(value));
  } catch { /* storage is blocked: it is forgotten with the page */ }
}

const NOTE = "kl-flash";
/** Keeps a message for the page that loads next in this tab. */
export function leaveNote(text: string): void {
  try { sessionStorage.setItem(NOTE, text); } catch { /* storage is blocked: it goes unsaid */ }
}
export function takeNote(): string | null {
  try {
    const text = sessionStorage.getItem(NOTE);
    sessionStorage.removeItem(NOTE);
    return text;
  } catch { return null; }
}
