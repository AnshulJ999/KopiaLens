import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import { repoKey } from "@/data/areas";

/** One folder kopia backs up, with its figures. */
export interface DashboardRow {
  source: string;
  snaps: number;
  files_latest: number | null;
  files_distinct: number | null;
  physical: number | null;
  accum: number | null;
  repo_pct: number | null;
  freeable: number | null;
  dedup: number | null;
  logical_latest: number | null;
  physical_latest: number | null;
  last_time: string | null;
  next_snapshot: string | null;
  /** The slot that passed without a backup. */
  missed_at?: string | null;
  overdue?: boolean;
  quiet?: boolean;
  pins: number;
}

export interface DashboardData {
  rows: DashboardRow[];
  union_total: number;
  /** The figures are older than the index; new ones are being worked out. */
  stale?: boolean;
  stale_build_in_progress?: boolean;
}

const ask = (repo: string, refresh: boolean, signal?: AbortSignal) =>
  api.get("/api/dashboard", { query: { repo, refresh }, signal }) as Promise<DashboardData>;

const SOON = 2000;
const TRIES = 10;

export const dashboardQuery = (repo: string) => queryOptions({
  queryKey: repoKey("dashboard", repo),
  queryFn: ({ signal }) => ask(repo, false, signal),
  // Older figures show at once, and the new ones as soon as they are ready.
  refetchInterval: ({ state }) =>
    (state.data?.stale || state.data?.stale_build_in_progress) && state.dataUpdateCount <= TRIES ? SOON : false,
});

/** Reads kopia's snapshot list again and works the figures out anew. */
export const askAnew = (repo: string) => ask(repo, true);
