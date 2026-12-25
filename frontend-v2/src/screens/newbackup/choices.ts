import { create } from "zustand";
import { withoutEnd } from "@/format/paths";

export type When = "follow" | "hour" | "day" | "week" | "hand";
export type Keep = "follow" | "month" | "year" | "years";
export type SetId = "mine" | "apps" | "user" | "drive";

/** What was chosen so far. It outlives the page, so looking something up elsewhere loses nothing. */
export interface Choices {
  /** Full paths, none of them inside another. */
  folders: readonly string[];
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

const EMPTY: Choices = { folders: [], lists: {}, rules: [], when: null, time: "22:00", day: 0, keep: null, description: "", step: 0, taken: false };
export const useChoices = create<Choices>()(() => EMPTY);
export const choose = (change: Partial<Choices>): void => useChoices.setState(change);
export const startOver = (): void => useChoices.setState(EMPTY);

const isWindows = (path: string) => !path.startsWith("/");
const same = (path: string): string => { const whole = withoutEnd(path); return isWindows(path) ? whole.toLowerCase() : whole; };
export const isSame = (a: string, b: string): boolean => same(a) === same(b);
/** `path` lies somewhere in `folder`. */
export function isInside(path: string, folder: string): boolean {
  const top = same(folder);
  return same(path) !== top && same(path).startsWith(top === "/" ? top : top + (isWindows(folder) ? "\\" : "/"));
}

/** The folder in the list that holds this one already; else it is added, and takes the place of those inside it. */
export function addFolder(path: string): string | null {
  const { folders } = useChoices.getState();
  const outer = folders.find((f) => isSame(f, path) || isInside(path, f));
  if (outer !== undefined) return outer;
  choose({ folders: [...folders.filter((f) => !isInside(f, path)), path] });
  return null;
}
export const dropFolder = (path: string): void => choose({ folders: useChoices.getState().folders.filter((f) => f !== path) });
export const isSet = (folders: readonly string[], set: readonly string[]): boolean =>
  folders.length === set.length && set.length > 0 && set.every((path) => folders.some((f) => isSame(f, path)));
