import ready from "./ready.json";

export type System = "windows" | "macos" | "linux";
export const LISTS = ["temp", "caches", "dev", "logs", "vm", "system", "programs", "games", "installers"] as const;
export type ListId = (typeof LISTS)[number];

interface ReadyList {
  /**
   * Ticked at first: what comes back by itself, or, for virtual machines, what would copy most of
   * itself again every day. The rest is up to the user.
   */
  on: boolean;
  /** Only worth offering for a whole drive. */
  drive?: boolean;
  /** As kopia reads them: with a slash inside, a rule starts at the backed-up folder, and "**" stands for any folders above. */
  rules: Partial<Record<System, readonly string[]>>;
}

/**
 * Ready-made exclusion rules. Names are only used where nobody calls their own folder that. The server reads the same file
 * for the folders of a drive whose earlier files it doesn't keep.
 */
export const READY = ready as Record<ListId, ReadyList>;

/** The rules that are in effect already, and one the user typed, stand among the lists by these names. */
export const NOW = "now";
const OWN = "own:";
export const ownId = (rule: string): string => OWN + rule;
export const ruleOf = (id: string): string | null => (id.startsWith(OWN) ? id.slice(OWN.length) : null);
export const isReady = (id: string): id is ListId => id in READY;

export const rulesOf = (id: string, system: System): readonly string[] => {
  const own = ruleOf(id);
  return own === null ? (isReady(id) ? READY[id].rules[system] ?? [] : []) : [own];
};
