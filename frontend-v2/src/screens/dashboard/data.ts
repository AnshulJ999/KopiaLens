import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import { repoKey } from "@/data/areas";

/** What React Query tells about an answer that was asked for more than once. */
interface Loads { data: DashboardData | undefined; dataUpdateCount: number }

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
  /** The last backup didn't come to its end. `last`: when one did, or null. */
  stopped?: { by: string; start: string; end: string; files: number; last: string | null } | null;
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
/** kopia can need most of a minute to see another program's backup, so after the first tries it is asked less often. */
const LATER = 5000;
const QUICK_TRIES = 5;
const TRIES = 20;
/** After this long without a try, waiting for new figures starts over. */
const OVER = 60_000;
/** How soon a repository that couldn't be read is tried again. */
const AGAIN = 60_000;
const waits = new Map<string, { from: number; last: number }>();

/** Asks again soon while new figures are being worked out, a few times for each such wait. */
function untilNew(repo: string, { data, dataUpdateCount }: Loads): number | false {
  if (!data?.stale && !data?.stale_build_in_progress) {
    waits.delete(repo);
    return false;
  }
  const now = Date.now();
  const before = waits.get(repo);
  const from = before && now - before.last < OVER ? before.from : dataUpdateCount;
  const tries = dataUpdateCount - from;
  if (tries >= TRIES) return false;
  waits.set(repo, { from, last: now });
  return tries < QUICK_TRIES ? SOON : LATER;
}

/** `every`: how often an open Dashboard looks for new figures, in seconds; 0 never. */
export const dashboardQuery = (repo: string, every = 0) => queryOptions({
  queryKey: repoKey("dashboard", repo),
  queryFn: ({ signal }) => ask(repo, false, signal),
  // Older figures show at once, and the new ones as soon as they are ready. A repository whose drive was away comes back by itself.
  refetchInterval: ({ state }) => (state.status === "error" ? AGAIN : untilNew(repo, state) || (every > 0 && every * 1000)),
});

/** Reads kopia's snapshot list again and works the figures out anew. */
export const askAnew = (repo: string) => ask(repo, true);
