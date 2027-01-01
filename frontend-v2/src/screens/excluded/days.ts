import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { openTab } from "@/address/view";
import { repoKey } from "@/data/areas";
import { queryClient } from "@/data/client";
import { allDrives, type DrivesState, drivesStateQuery } from "@/data/drives";
import * as format from "@/format/format";
import { isOneWay, separatorOf, withoutEnd } from "@/format/paths";
import { say } from "@/text/text";
import type { MenuEntry } from "@/ui/menu/entries";
import { notifyFailure } from "@/ui/notice";
import { showPro } from "@/ui/pro";

/** Each list of a drive is a snapshot, so a folder can be shown as it was on an earlier day. Day 0 is now. */
export type Day = Answer<"/api/drives/snapshots", "get">["snapshots"][number];
export type FolderThen = Answer<"/api/drives/browse", "get">;
export type Differences = Answer<"/api/drives/differences", "get">;

/** The drive a folder is on, and the names that lead there from its top, with "/" between them. */
export interface OnDrive { id: string; path: string; way: string; /** What its newest list holds. */ now: { files: number; bytes: number } }

/** `null`: the folder is on no drive that has a list. `drive`: the one of another computer it is on. */
export function onDrive(state: DrivesState, folder: string, drive: string): OnDrive | null {
  const separator = separatorOf(folder);
  const namesOf = (path: string) => withoutEnd(path).split(separator).filter(Boolean);
  const same = (name: string | undefined) => (separator === "\\" ? name?.toLowerCase() : name);
  const here = namesOf(folder);
  const mine = drive ? allDrives(state).filter((d) => d.id === drive) : state.drives;
  const fits = mine.filter((d) => d.on && d.list).map((d) => ({ ...d, top: namesOf(d.path) })).filter(({ top }) => top.every((name, i) => same(name) === same(here[i])));
  const found = fits.toSorted((a, b) => b.top.length - a.top.length)[0];
  return found ? { id: found.id, path: found.path, way: here.slice(found.top.length).join("/"), now: { files: found.list?.files ?? 0, bytes: found.list?.bytes ?? 0 } } : null;
}

/** The newest first. */
export const daysQuery = (repo: string, drive: string) => queryOptions({
  queryKey: repoKey("excluded", repo, "days", drive),
  queryFn: async ({ signal }) => (await api.get("/api/drives/snapshots", { query: { drive }, signal })).snapshots,
});
// The folder before stays, dimmed, until the next one is there, as long as it is of the same drive and day.
export const thenQuery = (repo: string, drive: string, day: number, way: string) => queryOptions({
  queryKey: repoKey("excluded", repo, "then", drive, day, way),
  queryFn: ({ signal }) => api.get("/api/drives/browse", { query: { drive, snapshot: day, path: way }, signal }),
  placeholderData: (before, last) => (last?.queryKey[3] === drive && last.queryKey[4] === day && isOneWay(`/${String(last.queryKey[5])}`, `/${way}`) ? before : undefined),
});
export const differencesQuery = (repo: string, drive: string, day: number, to: number, way: string) => queryOptions({
  queryKey: repoKey("excluded", repo, "differences", drive, day, to, way),
  queryFn: ({ signal }) => api.get("/api/drives/differences", { query: { drive, from: day, to, path: way }, signal }),
});

const startOfDay = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
/** Whole days between a time and today: 0 is today, 1 is yesterday. */
const daysAgo = (at: number): number => Math.round((startOfDay(new Date()) - startOfDay(format.toDate(at))) / 86_400_000);

/** "Yesterday, 9:11 PM", "Mon, Dec 28, 9:11 PM" */
export function dayName(day: Day | undefined): string {
  if (!day) return say({ key: "excluded:days.now" });
  const ago = daysAgo(day.at);
  if (ago > 1) return format.dayTime(day.at);
  return say({ key: ago === 1 ? "excluded:days.yesterday" : "excluded:days.today", values: { time: format.hourOf(day.at) } });
}

/** "G: as it was yesterday at 9:11 PM" */
export function asItWas(drive: string, day: Day): string {
  const ago = daysAgo(day.at);
  if (ago > 1) return say({ key: "excluded:then.title", values: { drive, when: format.dayTime(day.at) } });
  return say({ key: ago === 1 ? "excluded:then.titleYesterday" : "excluded:then.titleToday", values: { drive, time: format.hourOf(day.at) } });
}

/** Opens a day, or says what Pro gives where it is one of the older ones. */
export const openDay = (day: Day, go: (day: number) => void): void => (day.needs_pro ? showPro("history") : go(day.number));

const AGES = [{ heading: "excluded:days.week", most: 7 }, { heading: "excluded:days.month", most: 30 }, { heading: "excluded:days.older", most: Infinity }] as const;

/** Now, and every earlier day under how long ago it was. */
export function dayEntries(days: readonly Day[], open: number, go: (day: number) => void): MenuEntry[] {
  const groups = AGES.flatMap(({ heading, most }, i): MenuEntry[] => {
    const some = days.filter(({ at }) => daysAgo(at) <= most && daysAgo(at) > (AGES[i - 1]?.most ?? -1));
    return [{ heading: say({ key: heading }) }, ...some.map((d): MenuEntry => ({ id: String(d.number), label: dayName(d), aside: format.size(d.bytes), checked: d.number === open, testId: `day-${d.number}`, pro: d.needs_pro, run: () => openDay(d, go) }))];
  });
  return [{ id: "now", label: say({ key: "excluded:days.now" }), checked: open === 0, testId: "day-now", run: () => go(0) }, ...groups];
}

/**
 * The day before and the one after the one that is open. `null`: there is none. A newest day that holds the same as now has
 * nothing to show and is passed over.
 */
export function beside(days: readonly Day[], open: number, now: OnDrive["now"]): { earlier: Day | null; later: Day | "now" | null } {
  const [newest] = days;
  const first = newest && newest.files === now.files && newest.bytes === now.bytes && days.length > 1 ? 1 : 0;
  const at = open ? days.findIndex((d) => d.number === open) : first - 1;
  if (open && at < 0) return { earlier: null, later: null };
  return { earlier: days[at + 1] ?? null, later: !open ? null : at > first ? days[at - 1] ?? null : "now" };
}

/** Opens a drive as it was before today, or as far back as it goes. */
export async function openEarlier(repo: string, path: string, drive: string): Promise<void> {
  try {
    const on = onDrive(await queryClient.ensureQueryData(drivesStateQuery), path, drive);
    const days = (on ? await queryClient.fetchQuery(daysQuery(repo, on.id)) : []).filter((d) => !d.needs_pro);
    const day = days.find((d) => daysAgo(d.at) > 0) ?? days.at(-1);
    openTab(repo, "excluded", { folder: path, ...(drive && { drive }), ...(day && { day: day.number }) });
  } catch (error) {
    notifyFailure(error);
  }
}
