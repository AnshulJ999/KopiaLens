import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import { appKey, repoKey } from "./areas";
import { queryClient } from "./client";
import { isHeld, newDataWaits } from "./held";
import { markStale } from "./stale";

/** How current what KopiaLens knows about a repository is. */
export interface Freshness {
  repo: string;
  name: string;
  kind: string;
  via_server?: boolean;
  /** Seconds since 1970. */
  last_index: number | null;
  running: boolean;
  /** An update is waiting for its turn. */
  pending?: boolean;
  error?: string | null;
  waiting_for_scan?: boolean;
}

interface Answer {
  repos: Freshness[];
  pause?: { paused: boolean };
}

const BUSY = 5_000;
const QUIET = 20_000;
const LATE = 36 * 3600;

export const freshnessQuery = queryOptions({
  queryKey: appKey("freshness"),
  queryFn: async ({ signal, queryKey }) => {
    const before = queryClient.getQueryData<Answer>(queryKey);
    const now = await api.get("/api/index/freshness", { signal }) as Answer;
    for (const { repo, kind, last_index, running } of now.repos) {
      const old = before?.repos.find((r) => r.repo === repo);
      // The header says how far an index is, also of a run that the server started by itself.
      if (old && (old.running !== running || old.last_index !== last_index)) void queryClient.invalidateQueries({ queryKey: repoKey("indexStatus", repo) });
      if (!old || old.last_index === last_index) continue;
      if (markStale(queryClient, { type: kind === "backblaze" ? "backblaze-refreshed" : "index-published", repo }, isHeld())) newDataWaits();
    }
    return now;
  },
  staleTime: 0,
  // A first index can come any moment, and the page waits for it.
  refetchInterval: ({ state }) => (state.data?.repos.some((r) => r.running || r.pending || (r.kind === "kopia" && !r.via_server && !r.last_index)) ? BUSY : QUIET),
});

/** Older than a day and a half: a run was missed. One that was never indexed is new, not late, and an old Backblaze index is normal until there is newer data. */
export function isLate({ kind, via_server, running, pending, last_index }: Freshness, now = Date.now()): boolean {
  if (via_server || running) return false;
  return kind === "backblaze" ? !!pending : !!last_index && now / 1000 - last_index > LATE;
}

export const hasNews = (f: Freshness): boolean => !!f.error || !!f.pending || isLate(f);
