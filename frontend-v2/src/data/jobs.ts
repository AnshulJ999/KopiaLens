import { queryOptions } from "@tanstack/react-query";
import { create } from "zustand";
import { api, ApiError } from "@/api/client";
import { recall, remember } from "@/state/browser";
import { appKey } from "./areas";
import { queryClient } from "./client";
import { isHeld, newDataWaits } from "./held";
import { reloadIndexNotices } from "./notices";
import type { FieldChange } from "./policies";
import { type DataEvent, markStale } from "./stale";

/** Something long that KopiaLens runs with kopia: a delete, a restore, maintenance, a dry run. */
export interface Job {
  job_id: string;
  kind: string;
  kind_label: string;
  repo: string;
  label: string;
  dry: boolean;
  state: "running" | "done" | "failed" | "stopped" | "interrupted";
  /** Steps finished, of how many, and how many of them failed. */
  done: number;
  total: number;
  errors: number;
  /** How far a step is that can say so by itself, such as a backup. */
  progress_pct?: number | null;
  /** It adds rules and then deletes what they leave out. */
  also_deletes?: boolean;
  /** A rule couldn't be added, so the delete that was to follow it didn't run. */
  held?: boolean;
  /** Nothing of what it was to remove was there any more. */
  removed_nothing?: boolean;
  /** Snapshots it named that weren't there any more. */
  already_gone?: number;
  /** Snapshots it left alone, since no newer copy of them was there any more. */
  kept_last?: number;
  /** Files a restore kept as they are, though they differ from the backup. */
  kept_existing?: number;
  /** Files a restore had begun when it ended early, which it took away again. */
  removed_unfinished?: number;
  /** Files a restore was replacing when it ended early: neither the old nor the new ones, perhaps. */
  maybe_incomplete?: string[];
  created?: number;
  /** Null while it waits for indexing or for another change of the same repository. */
  started?: number | null;
  /** Its place among the jobs of its repository that wait, only while it does. Its state is "running" then too. */
  in_line?: number;
  finished?: number | null;
}

/** The percent that is done. Null while nobody can say: one step that reports nothing about itself. */
export function percentOf({ state, progress_pct, total, done }: Pick<Job, "state" | "progress_pct" | "total" | "done">): number | null {
  if (progress_pct !== null && progress_pct !== undefined) return Math.round(progress_pct);
  if (state === "running" && total <= 1) return null;
  return total ? Math.min(100, Math.round((done / total) * 100)) : 0;
}

/** What came of one policy that a job wrote. */
export interface JobResult {
  target: string;
  ok: boolean;
  matches?: boolean;
  error?: string;
  /** Its rules before, as they were meant to be, and as kopia has them now. */
  before?: string[];
  after?: string[];
  stored?: string[];
  fields?: FieldChange[];
}

/** What a restore couldn't restore. The list of jobs has only the numbers. */
export interface NotRestored {
  count: number;
  /** How many of them are folders, with everything in them. */
  folders: number;
  items?: { path: string; is_dir: boolean; why: "unreadable" | "full" | "in_use" | "denied" | "name" | "other"; said: string }[];
}

export interface JobStatus extends Job {
  /** A running backup whose storage doesn't answer: since when, in seconds. */
  storage_silent_since?: number;
  error: string | null;
  elapsed: number;
  line_count: number;
  lines?: string[];
  cursor: number;
  progress_text?: string;
  counters?: Record<string, { value?: number; level?: string; units?: string } | null>;
  freed?: { freed: number; after: number } | null;
  not_restored?: NotRestored;
  results?: JobResult[];
  commands_text?: string;
  target?: string;
  rc?: number | null;
  /** Where all of its output is, also what isn't sent here. */
  log_path?: string;
  /** Lines that were gone before they were asked for. */
  skipped?: number;
  /** What kopia said a dry run would do. */
  summary?: { entries?: number; snapshots?: number; final_line?: string };
}

/** A job with all the output read so far, but for the `early` lines that were let go. */
export interface FollowedJob extends JobStatus {
  /** A restore that replaces files which differ from the backup. */
  replaces_files?: boolean;
  lines: string[];
  early: number;
}

const DAY = 24 * 3600;
const SEEN_KEPT = 100;
const LINES_KEPT = 5000;
const BUSY = 5_000;
const QUIET = 20_000;

/** Finished jobs whose panel was opened: a failure nobody has looked at stays in the header. */
const useSeen = create<{ seen: readonly string[] }>()(() => ({ seen: recall("kl-jobseen", []) }));
export function markSeen(id: string): void {
  const { seen } = useSeen.getState();
  if (seen.at(-1) === id) return;
  const next = [...seen.filter((x) => x !== id), id].slice(-SEEN_KEPT);
  useSeen.setState({ seen: next });
  remember("kl-jobseen", next);
}
export const useSeenJobs = (): readonly string[] => useSeen((s) => s.seen);

/** What a finished job made out of date. What comes from the index changes later, when a new index is published. */
function changedBy({ kind, repo, held, also_deletes: deletes }: Job): DataEvent | null {
  switch (kind) {
    case "snapshot_create": case "source_delete": return { type: "snapshots-changed", repo, created: true };
    case "snapshot_pin": case "snapshot_delete": case "remove_files": case "prune_versions": return { type: "snapshots-changed", repo };
    case "policy_write":
      if (deletes && !held) markStale(queryClient, { type: "snapshots-changed", repo }, isHeld());
      return { type: "policies-changed", repo };
    case "maintenance": case "blob_stats": return { type: "repository-checked", repo };
    default: return null;
  }
}

let handled: Set<string> | null = null;

/** Every job the app knows, the finished ones included. Polled, since jobs also start elsewhere. */
export const jobsQuery = queryOptions({
  queryKey: appKey("jobs"),
  queryFn: async ({ signal }) => {
    const { jobs = [] } = await api.get("/api/jobs/list", { signal }) as { jobs?: Job[] };
    const finished = jobs.filter((j) => j.state !== "running");
    // What had already ended when the page opened changed nothing since.
    const before = handled ?? new Set(finished.map((j) => j.job_id));
    handled = before;
    for (const job of finished) {
      if (before.has(job.job_id)) continue;
      before.add(job.job_id);
      const event = job.dry ? null : changedBy(job);
      if (event && markStale(queryClient, event, isHeld())) newDataWaits();
      void queryClient.invalidateQueries({ queryKey: pendingQuery.queryKey });
      if (event?.type === "snapshots-changed") {
        void reloadIndexNotices();
        // The first backup of a repository is indexed at once.
        void queryClient.invalidateQueries({ queryKey: appKey("freshness") });
      }
    }
    return jobs;
  },
  staleTime: 0,
  refetchInterval: ({ state }) => (state.error || state.data?.some((j) => j.state === "running") ? BUSY : QUIET),
});

/** Running jobs, and for a day the ones that went wrong and nobody opened. `now` in milliseconds. */
export const worthShowing = (jobs: readonly Job[], seen: readonly string[], now: number): Job[] =>
  jobs.filter((j) => j.state === "running" || ((j.state === "failed" || j.state === "interrupted" || (j.state === "done" && (j.errors > 0 || !!j.removed_nothing)))
    && !seen.includes(j.job_id) && now / 1000 - (j.finished || j.created || 0) < DAY));

/** One job, followed line by line while it runs. */
export const jobQuery = (id: string) => queryOptions({
  queryKey: appKey("job", id),
  queryFn: async ({ signal, queryKey }): Promise<FollowedJob> => {
    const before = queryClient.getQueryData<FollowedJob>(queryKey);
    let now: JobStatus;
    try {
      now = await api.get("/api/jobs/status", { query: { job_id: id, after: before?.cursor ?? 0 }, signal }) as JobStatus;
    } catch (error) {
      // Gone from KopiaLens's memory and history: never leave a chip that can't open.
      if (error instanceof ApiError && error.status === 404) markSeen(id);
      throw error;
    }
    if (now.state !== "running") {
      markSeen(id);
      if (before?.state === "running" || !before) void queryClient.invalidateQueries({ queryKey: jobsQuery.queryKey });
    }
    const lines = [...(before?.lines ?? []), ...(now.lines ?? [])];
    const over = Math.max(0, lines.length - LINES_KEPT);
    return { ...now, cursor: now.lines?.length ? now.cursor : before?.cursor ?? 0, lines: lines.slice(over), early: (before?.early ?? 0) + over };
  },
  structuralSharing: false,
  staleTime: 0,
  refetchInterval: ({ state }) => (state.data?.state === "running" ? 1000 : false),
});

/** An index update that waits: for deletes to be over, or for its turn. */
export interface PendingIndex {
  repo: string;
  reason: string;
  /** When it starts, by this computer's clock. */
  due: number;
}

export const pendingQuery = queryOptions({
  queryKey: appKey("index-pending"),
  queryFn: async ({ signal }): Promise<PendingIndex[]> => {
    const { pending = [], now } = await api.get("/api/index/pending", { signal }) as { pending?: PendingIndex[]; now: number };
    const ahead = Date.now() / 1000 - now;
    return pending.map((p) => ({ ...p, due: p.due + ahead }));
  },
  staleTime: 0,
  refetchInterval: ({ state }) => (state.data?.length ? BUSY : QUIET),
});
