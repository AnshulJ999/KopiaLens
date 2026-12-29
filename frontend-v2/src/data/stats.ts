import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { repoKey } from "./areas";

export type RepositoryStats = Answer<"/api/stats", "get">;
/** Bytes a second. */
export type SpeedLimits = Answer<"/api/repository/limits", "post">["limits"];

/** What kopia says about a repository: its storage, content, maintenance and settings. */
export const statsQuery = (repo: string) => queryOptions({
  queryKey: repoKey("stats", repo),
  queryFn: ({ signal }) => api.get("/api/stats", { query: { repo }, signal }),
});
/** The same as it was last read, up to a day ago: for pages that show some of it beside other things. Free space is always today's. */
export const keptStatsQuery = (repo: string) => queryOptions({
  queryKey: repoKey("stats", repo, "kept"),
  queryFn: ({ signal }) => api.get("/api/stats", { query: { repo, kept: true }, signal }),
});
/** Asks kopia again, which takes a few seconds. */
export const readStatsAgain = (repo: string) => api.get("/api/stats", { query: { repo, refresh: true } });
