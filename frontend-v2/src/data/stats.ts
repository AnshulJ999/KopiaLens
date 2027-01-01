import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { repoKey } from "./areas";

export type RepositoryStats = Answer<"/api/stats", "get">;
/** Bytes a second. */
export type SpeedLimits = Answer<"/api/repository/limits", "post">["limits"];

/** The checks that say that maintenance didn't run for too long. */
export const LATE_MAINTENANCE: ReadonlySet<string> = new Set(["maintenance-never", "maintenance-stale", "maintenance-full-late"]);

/** While the server reads newer facts behind an answer, it is asked again. */
const refetchInterval = ({ state: { data } }: { state: { data: RepositoryStats | undefined } }) => (data?.refreshing ? 3000 : false);

/** What kopia says about a repository: its storage, content, maintenance and settings. */
export const statsQuery = (repo: string) => queryOptions({
  queryKey: repoKey("stats", repo),
  queryFn: ({ signal }) => api.get("/api/stats", { query: { repo }, signal }),
  refetchInterval,
});
/** The same as it was last read, up to a day ago: for pages that show some of it beside other things. Free space and maintenance are newer. */
export const keptStatsQuery = (repo: string) => queryOptions({
  queryKey: repoKey("stats", repo, "kept"),
  queryFn: ({ signal }) => api.get("/api/stats", { query: { repo, kept: true }, signal }),
  refetchInterval,
});
/** Asks kopia again, which takes a few seconds. */
export const readStatsAgain = (repo: string) => api.get("/api/stats", { query: { repo, refresh: true } });
