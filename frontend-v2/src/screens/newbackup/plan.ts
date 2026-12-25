import { GLOBAL } from "@/data/policies";
import { toDate } from "@/format/format";
import { separatorOf, withoutEnd } from "@/format/paths";
import type { Choices, Keep, When } from "./choices";
import { type Draft, type FolderFacts, inEffect, type Measure } from "./facts";
import { isReady, LISTS, NOW, ownId, READY, ruleOf, rulesOf, type System } from "./lists";

/** Works out what the choices come to. It asks for nothing and knows nothing of the page. */

/** Less than this isn't worth a decision. */
const WORTH = 10_000_000;

const isTop = (path: string): boolean => /^[A-Za-z]:\\?$/.test(path) || path === "/";

/** The lists to measure: the ready-made ones that make sense for these folders, and the user's own rules. */
export const offeredLists = (system: System, folders: readonly string[], ownRules: readonly string[]): { id: string; rules: readonly string[] }[] => [
  ...LISTS.filter((id) => READY[id].rules[system] && (!READY[id].drive || folders.some(isTop))),
  ...ownRules.map(ownId),
].map((id) => ({ id, rules: rulesOf(id, system) }));

export interface ListFigure {
  id: string;
  on: boolean;
  /** What it leaves out that isn't left out already; null where sizes aren't known. */
  bytes: number | null;
  count: number;
  examples: Measure["found"][string]["examples"];
  /** Kopia can't read the rule. */
  unread: boolean;
}

export interface Figures {
  size: number | null;
  files: number | null;
  /** Left out by the rules that are in effect already, and by those plus the ticked ones. */
  already: number;
  out: number;
  left: number | null;
  lists: readonly ListFigure[];
  /** False where nothing can say how big a folder is. */
  isSized: boolean;
  isMeasuring: boolean;
}

const EXAMPLES = 6;
export const isOn = (id: string, { lists }: Pick<Choices, "lists">): boolean => lists[id] ?? (isReady(id) ? READY[id].on : true);

export function figuresOf(folders: readonly FolderFacts[], system: System, choices: Pick<Choices, "lists" | "rules">): Figures {
  const measures = folders.flatMap((f) => (f.measure ? [f.measure] : []));
  const isMeasuring = folders.some((f) => f.isMeasuring && !f.problem);
  const canLook = measures.every((m) => m.available);
  const isSized = measures.every((m) => m.sized) && canLook;
  const parts = measures.flatMap((m) => m.parts);
  const sum = (wanted: (lists: readonly string[]) => boolean) => parts.reduce((all, p) => (wanted(p.lists) ? all + p.bytes : all), 0);
  const known = (of: "size" | "files"): number | null => (folders.length && folders.every((f) => f[of] !== null) ? folders.reduce((all, f) => all + (f[of] ?? 0), 0) : null);

  const lists = offeredLists(system, folders.map((f) => f.path), choices.rules).map(({ id }): ListFigure => {
    const found = measures.flatMap((m) => m.found[id] ?? []);
    return {
      id, on: isOn(id, choices), bytes: isSized ? sum((all) => all.includes(id) && !all.includes(NOW)) : null, count: found.reduce((n, f) => n + f.count, 0),
      examples: found.flatMap((f) => f.examples).toSorted((a, b) => (b.size ?? 0) - (a.size ?? 0)).slice(0, EXAMPLES),
      unread: measures.some((m) => m.unread.includes(ruleOf(id) ?? "")),
    };
  }).filter((l) => ruleOf(l.id) !== null || (measures.length > 0 && (!canLook || (l.bytes === null ? l.count > 0 : l.bytes >= WORTH))));

  const on = new Set([NOW, ...lists.filter((l) => l.on).map((l) => l.id)]);
  const size = known("size");
  const out = sum((all) => all.some((id) => on.has(id)));
  return { size, files: known("files"), already: sum((all) => all.includes(NOW)), out, left: size === null || !isSized ? size : Math.max(0, size - out), lists, isSized, isMeasuring };
}

/** kopia's fields for a schedule. `own`: a folder's own policy, which has to stop what it would inherit. */
export function scheduleFields(when: When, { time, day }: Pick<Choices, "time" | "day">, own: { inheritsCron: boolean } | null): Record<string, unknown> {
  if (when === "follow") return {};
  const [hour = 22, min = 0] = time.split(":").map(Number);
  const none = { "scheduling.intervalSeconds": null, "scheduling.timeOfDay": null, "scheduling.cron": null, "scheduling.manual": null, "scheduling.noParentTimeOfDay": own ? true : null };
  switch (when) {
    case "hand": return { ...none, "scheduling.noParentTimeOfDay": null, "scheduling.runMissed": null, "scheduling.manual": true };
    case "hour": return { ...none, "scheduling.intervalSeconds": 3600 };
    // Cron lines replace the ones set above; times of day would only be added to them.
    case "day": return { ...none, ...(own?.inheritsCron ? { "scheduling.cron": [`${min} ${hour} * * *`] } : { "scheduling.timeOfDay": [{ hour, min }] }), "scheduling.runMissed": true };
    case "week": return { ...none, "scheduling.cron": [`${min} ${hour} * * ${day}`], "scheduling.runMissed": true };
  }
}

const MINUTE = 60_000;
/** The next turn of a schedule. For a folder without a backup the server may name this moment before it. */
export function nextTurn(draft: Draft | undefined, isNew: boolean, now: number): string | null {
  const [first = null, second = null] = draft?.next_snapshots ?? [];
  return isNew && first && second && toDate(first).getTime() - now < MINUTE ? second : first;
}

const SOON = 30 * MINUTE;
/**
 * kopia takes a folder without a backup for one whose backup was missed. Where it catches up on those,
 * and with an interval, it starts at once instead of at the time that was set (NextSnapshotTime in its
 * scheduling_policy.go), unless that is close anyway.
 */
export function startsAtOnce(draft: Draft | undefined, next: string | null, now: number): boolean {
  const { manual, intervalSeconds, runMissed } = inEffect(draft).scheduling ?? {};
  return next !== null && !manual && (!!intervalSeconds || (!!runMissed && toDate(next).getTime() - now > SOON));
}

/** How many of each kind are kept: days, weeks, months, years. */
export const KEEPS: Record<Exclude<Keep, "follow">, readonly [days: number, weeks: number, months: number, years: number]> = {
  month: [30, 0, 0, 0], year: [30, 13, 12, 0], years: [30, 13, 12, 5],
};
export function keepFields(keep: Keep, when: When): Record<string, unknown> {
  if (keep === "follow") return {};
  const [days, weeks, months, years] = KEEPS[keep];
  return {
    "retention.keepLatest": 10, "retention.keepHourly": when === "hour" ? 24 : 0, "retention.keepDaily": days,
    "retention.keepWeekly": weeks, "retention.keepMonthly": months, "retention.keepAnnual": years,
  };
}

export interface Write {
  target: string;
  add: string[];
  fields: Record<string, unknown>;
}

/** The choices that hold when the user made none. A first backup has nothing to follow. */
export const settled = (choices: Choices, isFirst: boolean, isScheduled: boolean): { when: When; keep: Keep } => ({
  when: choices.when ?? (isFirst || !isScheduled ? "day" : "follow"), keep: choices.keep ?? (isFirst ? "year" : "follow"),
});

/**
 * What has to be written, by policy. Rules are shared: each goes where the folder gets its rules from
 * now, since a list of its own would replace those. In an empty repository everything goes into the
 * Global policy. Elsewhere a schedule and what is kept become the folder's own, when they differ.
 */
export function writesFor(folders: readonly FolderFacts[], figures: Figures, system: System, choices: Choices, isFirst: boolean, { when, keep }: { when: When; keep: Keep }): Write[] {
  const writes = new Map<string, Write>();
  const of = (target: string): Write => {
    const write = writes.get(target) ?? { target, add: [], fields: {} };
    writes.set(target, write);
    return write;
  };
  const ticked = figures.lists.filter((l) => l.on && !l.unread);
  for (const f of folders) {
    const { available = false, found = {} } = f.measure ?? {};
    // A list that finds nothing in this folder has no business in its policy.
    const rules = ticked.filter((l) => !available || ruleOf(l.id) !== null || (found[l.id]?.count ?? 0) > 0).flatMap((l) => rulesOf(l.id, system)).filter((r) => !f.rules.includes(r));
    if (rules.length) {
      const write = of(isFirst ? GLOBAL : f.rulesFrom);
      write.add = [...new Set([...write.add, ...rules])];
    }
    if (isFirst) continue;
    const fields = { ...scheduleFields(when, choices, { inheritsCron: !!inEffect(f.draft).scheduling?.cron?.length }), ...keepFields(keep, when) };
    if (Object.keys(fields).length) Object.assign(of(f.source).fields, fields);
  }
  if (isFirst && folders.length) Object.assign(of(GLOBAL).fields, scheduleFields(when, choices, null), keepFields(keep, when));
  return [...writes.values()];
}

/** The rule that keeps the repository's own folder out of a backup of the folder it lies in. */
export function ruleFor(path: string, folder: string): string {
  const rest = withoutEnd(path).slice(withoutEnd(folder).length);
  return `/${rest.split(separatorOf(folder)).filter(Boolean).join("/")}/`;
}
