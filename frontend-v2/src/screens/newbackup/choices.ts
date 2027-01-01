import { create } from "zustand";
import { withoutEnd } from "@/format/paths";

export type When = "follow" | "hour" | "day" | "week" | "hand";
export type Keep = "follow" | "month" | "year" | "years";
export type SetId = "mine" | "apps" | "user" | "drive";

/** What was chosen so far. It outlives the page, so looking something up elsewhere loses nothing. */
export interface Choices {
  /** Full paths, none of them inside another. */
  folders: readonly string[];
  /** Those of them that were typed or picked, not part of a ready-made set. */
  byHand: readonly string[];
  /** Lists of rules that were switched by hand; the others are as they come. */
  lists: Readonly<Record<string, boolean>>;
  /** Rules the user typed. */
  rules: readonly string[];
  /** Null: whatever suits the repository. */
  when: When | null;
  time: string;
  /** 0 is Sunday, as in a cron line. */
  day: number;
  keep: Keep | null;
  description: string;
  /** Step by step: the open one. */
  step: number;
  /** Suggestions first: one was taken, or none wanted. */
  taken: boolean;
}

const EMPTY: Choices = { folders: [], byHand: [], lists: {}, rules: [], when: null, time: "22:00", day: 0, keep: null, description: "", step: 0, taken: false };
export const useChoices = create<Choices>()(() => EMPTY);
export const choose = (change: Partial<Choices>): void => useChoices.setState(change);
/** Clears everything, and gives back what there was. */
export function startOver(): Choices {
  const before = useChoices.getState();
  useChoices.setState(EMPTY);
  return before;
}
/** Whether something was chosen that starting over would take away. */
export const isStarted = (c: Choices): boolean =>
  c.folders.length > 0 || c.rules.length > 0 || Object.keys(c.lists).length > 0 || c.when !== null || c.keep !== null || c.description !== "";

const isWindows = (path: string) => !path.startsWith("/");
const same = (path: string): string => { const whole = withoutEnd(path); return isWindows(path) ? whole.toLowerCase() : whole; };
export const isSame = (a: string, b: string): boolean => same(a) === same(b);
/** `path` lies somewhere in `folder`. */
export function isInside(path: string, folder: string): boolean {
  const top = same(folder);
  return same(path) !== top && same(path).startsWith(top === "/" ? top : top + (isWindows(folder) ? "\\" : "/"));
}
/** The folder in the list that has this one already. */
const holderOf = (path: string, folders: readonly string[]): string | undefined => folders.find((f) => isSame(f, path) || isInside(path, f));

/** The folder in the list that holds this one already; else it is added, and takes the place of those inside it. */
export function addFolder(path: string): string | null {
  const { folders, byHand } = useChoices.getState();
  const outer = holderOf(path, folders);
  if (outer !== undefined) return outer;
  const beside = (all: readonly string[]) => [...all.filter((f) => !isInside(f, path)), path];
  choose({ folders: beside(folders), byHand: beside(byHand) });
  return null;
}
export function dropFolder(path: string): void {
  const { folders, byHand } = useChoices.getState();
  choose({ folders: folders.filter((f) => f !== path), byHand: byHand.filter((f) => f !== path) });
}

/**
 * Takes a ready-made set in the place of the one before; folders that were added by hand stay. Returns
 * the one of those that has everything in the set already, since nothing changes then.
 */
export function takeSet(set: readonly string[]): string | null {
  const { byHand } = useChoices.getState();
  const fresh = set.filter((path) => holderOf(path, byHand) === undefined);
  const [first] = set;
  if (!fresh.length) return (first !== undefined && holderOf(first, byHand)) || null;
  const own = byHand.filter((f) => holderOf(f, fresh) === undefined);
  choose({ folders: [...fresh, ...own], byHand: own });
  return null;
}
/** Whether a set is what was taken. Some of its folders can have been there already, added by hand. */
export function isTaken({ folders, byHand }: Pick<Choices, "folders" | "byHand">, set: readonly string[]): boolean {
  const rest = folders.filter((f) => !byHand.includes(f));
  return rest.length > 0 && rest.every((f) => set.some((path) => isSame(f, path))) && set.every((path) => holderOf(path, folders) !== undefined);
}
