import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { appKey } from "./areas";
import { queryClient } from "./client";

export type Tasks = Answer<"/api/tasks", "get">;
export type Task = Tasks["tasks"][number];
type Detail = Answer<"/api/tasks/detail", "get">;

/** A backup, a maintenance run or a KopiaLens job, of every repository: those that run and those that ran. */
export const tasksQuery = queryOptions({
  queryKey: appKey("tasks"),
  queryFn: ({ signal }) => api.get("/api/tasks", { signal }),
  staleTime: 0,
});

/** Which text of a task is read: its own output, or everything kopia wrote about it. */
export type TaskLog = "own" | "kopia";

/** A task with all the output read so far. */
export interface FollowedTask extends Detail {
  /** kopia's log was longer than what is sent. */
  cut: boolean;
}

const LINES_KEPT = 5000;

export const taskQuery = (id: string, log: TaskLog) => queryOptions({
  queryKey: appKey("task", id, log),
  queryFn: async ({ signal, queryKey }): Promise<FollowedTask> => {
    const before = queryClient.getQueryData<FollowedTask>(queryKey);
    const now = await api.get("/api/tasks/detail", { query: { id, after: before?.cursor ?? 0, log: log === "kopia" ? log : undefined }, signal });
    return { ...now, cursor: now.cursor || (before?.cursor ?? 0), lines: [...(before?.lines ?? []), ...now.lines].slice(-LINES_KEPT), cut: !!now.skipped_earlier || !!before?.cut };
  },
  structuralSharing: false,
  staleTime: 0,
  refetchInterval: ({ state }) => (state.data?.status === "running" ? 1500 : false),
});

const counter = ({ counters }: Pick<Task, "counters">, name: string): number => Number(counters[name]?.value ?? 0);

/** The figures a list shows of a task; 0 where it doesn't have them. */
export const figuresOf = (task: Task) => ({
  files: counter(task, "Hashed Files") + counter(task, "Cached Files"), hashed: counter(task, "Hashed Bytes"), cached: counter(task, "Cached Bytes"), uploaded: counter(task, "Uploaded Bytes"), errors: counter(task, "Errors"),
});

/** How long it ran, or has run so far; null while it waits for its turn. */
export const secondsOf = ({ start, end, in_line }: Pick<Task, "start" | "end" | "in_line">, now: number): number | null => (start && !in_line ? Math.max(0, (end || now / 1000) - start) : null);

/** Too early to say how long the rest takes. */
const SETTLING = 10;

/** How far a running task is, in percent, and how many seconds the rest takes at this rate; null where nobody can say. */
export function progressOf(task: Pick<Task, "status" | "start" | "end" | "counters" | "done" | "total">, now: number): { percent: number | null; left: number | null } {
  if (task.status !== "running") return { percent: null, left: null };
  const { done = 0, total = 0 } = task;
  if (total && total > 1) return { percent: Math.round(((done ?? 0) / total) * 100), left: null };
  // A backup by KopiaLens's own kopia server says how much there is and how much it has been through.
  const [all, through] = [counter(task, "Estimated Bytes"), counter(task, "Processed Bytes") || counter(task, "Hashed Bytes") + counter(task, "Cached Bytes")];
  if (!all || !through) return { percent: null, left: null };
  const share = Math.min(1, through / all);
  const seconds = secondsOf(task, now) ?? 0;
  return { percent: Math.min(99, Math.floor(share * 100)), left: seconds > SETTLING && share < 1 ? (seconds * (1 - share)) / share : null };
}

export async function stopTask(id: string): Promise<void> {
  await api.post("/api/tasks/cancel", { id });
  await Promise.all([queryClient.invalidateQueries({ queryKey: tasksQuery.queryKey }), queryClient.invalidateQueries({ queryKey: appKey("task", id) })]);
}
