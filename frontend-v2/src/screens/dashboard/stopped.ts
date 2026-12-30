import * as format from "@/format/format";
import { say } from "@/text/text";
import type { DashboardRow } from "./data";

/** Dismissing one says nothing about the next: another stopped backup of the same folder is news. */
export const stoppedName = ({ repo, source, stopped }: DashboardRow & { repo: string }): string | null => (stopped ? `stopped|${repo}|${source}|${stopped.start}` : null);

/** When the last backup that came to its end did so. */
export const lastWhole = ({ stopped, last_time: last }: DashboardRow): string | null => (stopped ? stopped.last : last);

/** What is known of a folder's stopped backup, a line for each fact. */
export function stoppedLines({ stopped }: DashboardRow): string[] {
  if (!stopped) return [];
  const seconds = (format.toDate(stopped.end).getTime() - format.toDate(stopped.start).getTime()) / 1000;
  return [
    say({ key: "dashboard:stopped.after", values: { when: format.moment(stopped.start), time: format.duration(seconds) } }),
    say({ key: "dashboard:stopped.files", values: { count: stopped.files, shown: format.count(stopped.files) } }),
    stopped.last ? say({ key: "dashboard:stopped.last", values: { when: format.moment(stopped.last) } }) : say({ key: "dashboard:stopped.never" }),
  ];
}
