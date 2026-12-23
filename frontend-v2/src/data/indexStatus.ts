import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import { repoKey } from "./areas";
import { queryClient } from "./client";
import { freshnessQuery } from "./freshness";

/** One repository's index: how much of it is read, and whether a run is going on. */
export interface IndexStatus {
  via_server?: boolean;
  never_indexed?: boolean;
  building?: boolean;
  indexed_snapshots?: number;
  snapshots?: number;
  progress?: { pct?: number | null };
  pct?: number | null;
}

const WHILE_BUILDING = 3000;

export const indexStatusQuery = (repo: string) => queryOptions({
  queryKey: repoKey("indexStatus", repo),
  queryFn: ({ signal }) => api.get("/api/index/status", { query: { repo }, signal }) as Promise<IndexStatus>,
  refetchInterval: ({ state }) => (state.data?.building ? WHILE_BUILDING : false),
});

/** The share that is done, when the run can honestly say it. */
export function percentDone({ progress, pct }: IndexStatus): number | null {
  const value = progress?.pct ?? pct;
  return value === null || value === undefined ? null : Math.round(Math.min(100, Math.max(0, value)));
}

export async function startIndex(repo: string): Promise<void> {
  await api.post("/api/index/build", undefined, { query: { repo } });
  await Promise.all([
    queryClient.invalidateQueries({ queryKey: repoKey("indexStatus", repo) }),
    queryClient.invalidateQueries({ queryKey: freshnessQuery.queryKey }),
  ]);
}

/** Reads kopia's snapshot list again, then loads the open view with it. */
export async function refreshRepo(repo: string): Promise<void> {
  await api.get("/api/sources", { query: { repo, force: true } });
  await queryClient.invalidateQueries({ predicate: ({ queryKey }) => queryKey[1] === repo });
}
