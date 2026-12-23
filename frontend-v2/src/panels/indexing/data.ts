import { queryOptions, useQuery } from "@tanstack/react-query";
import { api } from "@/api/client";
import { repoKey } from "@/data/areas";
import { queryClient } from "@/data/client";
import { freshnessQuery } from "@/data/freshness";

export const EVERY = 2000;
const KEPT = 2000;

interface FollowedLog {
  lines: string[];
  /** Where the next request goes on. */
  cursor: number;
}

/** The worker's log from the first line of the current run. `since` tells one opening of the panel from the next, which reads it again. */
export const indexLogQuery = (repo: string, since: number) => queryOptions({
  queryKey: repoKey("indexStatus", repo, "log", since),
  queryFn: async ({ signal, queryKey }): Promise<FollowedLog> => {
    const before = queryClient.getQueryData<FollowedLog>(queryKey);
    const now = await api.get("/api/index/log", { query: { repo, after: before?.cursor ?? 0 }, signal });
    return { lines: [...(before?.lines ?? []), ...now.lines].slice(-KEPT), cursor: now.lines.length ? now.cursor : before?.cursor ?? 0 };
  },
  structuralSharing: false,
  staleTime: 0,
  gcTime: 0,
  refetchInterval: EVERY,
});

/** The repository that is being indexed now, since the nightly run goes through all of them; otherwise the one asked for. */
export function useIndexedNow(repo: string): string {
  const { data } = useQuery({ ...freshnessQuery, select: ({ repos }) => repos.find((r) => r.running && r.kind !== "backblaze")?.repo });
  return data ?? repo;
}
