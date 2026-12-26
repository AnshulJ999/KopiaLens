import { folderOf } from "@/data/owners";
import { progressOf, secondsOf, type Task } from "@/data/tasks";
import * as format from "@/format/format";
import { say } from "@/text/text";
import type { Tone } from "@/ui/table/columns";

const TONE: Record<string, Tone> = { running: "warn", success: "ok", warning: "warn", failed: "danger", canceled: "neutral", canceling: "warn", interrupted: "warn" };
const KNOWN = ["running", "success", "warning", "failed", "canceled", "canceling", "interrupted"] as const;

export const toneOf = ({ status }: Pick<Task, "status">): Tone => TONE[status] ?? "neutral";
/** kopia may have states of its own, which show as it names them. */
export const statusText = ({ status }: Pick<Task, "status">): string => {
  const known = KNOWN.find((k) => k === status);
  return known ? say({ key: `tasks:status.${known}` }) : status;
};

/** The folder of a backup, or what else a task is about. */
export const whatOf = ({ source, description }: Pick<Task, "source" | "description">): string => (source ? folderOf(source) : description);

const NAMED = 5;
/** Which old snapshots went after a backup, because of the retention rules. */
export function removedOf({ count, taken }: NonNullable<Task["removed"]>): string {
  const named = taken.slice(0, NAMED).map((at) => format.moment(at));
  const more = count - named.length;
  return say({ key: "tasks:removed", values: { count, when: [...named, ...(more > 0 ? [say({ key: "tasks:more", values: { count: more } })] : [])].join("; ") } });
}

/** The first line of an open task: how it ended, or how it is going. */
export function summaryOf(task: Pick<Task, "status" | "start" | "end" | "counters" | "done" | "total" | "error" | "progress">, now: number): string {
  const took = format.duration(secondsOf(task, now) ?? 0);
  switch (task.status) {
    case "running": {
      const { percent, left } = progressOf(task, now);
      return [
        say({ key: "tasks:summary.running", values: { took } }), task.progress, percent === null ? "" : say({ key: "tasks:summary.percent", values: { percent } }), left === null ? "" : say({ key: "tasks:summary.left", values: { left: format.duration(left) } }),
      ].filter(Boolean).join(" · ");
    }
    case "success": return say({ key: "tasks:summary.success", values: { took } });
    case "warning": return task.error && !task.counters.Errors ? task.error : say({ key: "tasks:summary.warning", values: { took } });
    case "failed": return task.error || statusText(task);
    case "interrupted": return say({ key: "tasks:summary.interrupted" });
    default: return statusText(task);
  }
}
