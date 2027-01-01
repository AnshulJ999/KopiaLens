import { keepPreviousData, queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { repoKey } from "@/data/areas";
import { isOneWay } from "@/format/paths";

/** What each page asks for. All of it comes from KopiaLens's own index of Backblaze's lists. */
type Row<A> = A extends { rows: readonly (infer R)[] } ? R : never;

export type DriveTotals = Row<Answer<"/api/backblaze/overview", "get">>;
export type Stats = Answer<"/api/backblaze/stats", "get">;
export type ChurnRow = Row<Answer<"/api/backblaze/churn", "get">>;
export type QueueFolder = Answer<"/api/backblaze/queue", "get">["by_folder"][number];
export type Sessions = Answer<"/api/backblaze/sessions", "get">;
export type Exclusions = Answer<"/api/backblaze/exclusions", "get">;
export type NamedFolder = Row<Answer<"/api/backblaze/naming-gap", "get">>;
export type FoundFile = Row<Answer<"/api/backblaze/search", "get">>;
export type FolderGroup = Row<Answer<"/api/backblaze/group-by-folder", "get">>;
export type Entry = Answer<"/api/backblaze/folder", "get">["children"][number];

interface Filters {
  q: string;
  words: string;
  drive: string | undefined;
  status: string;
  ext: string | undefined;
  ext_exclude: string | undefined;
}
export const searchQuery = (repo: string, ask: Filters & { sort: string; direction: string; limit: number; offset: number }) => queryOptions({
  queryKey: repoKey("backblaze", repo, "search", ask),
  queryFn: ({ signal }) => api.get("/api/backblaze/search", { query: { ...ask }, signal }),
  placeholderData: keepPreviousData,
});

export const foldersQuery = (repo: string, ask: Filters & { depth: number; top: number }) => queryOptions({
  queryKey: repoKey("backblaze", repo, "folders", ask),
  queryFn: ({ signal }) => api.get("/api/backblaze/group-by-folder", { query: { ...ask }, signal }),
  placeholderData: keepPreviousData,
});

/** What is in one folder. The folder before stays, dimmed, until the next one is there, unless it is somewhere else altogether. */
export const folderQuery = (repo: string, prefix: string) => queryOptions({
  queryKey: repoKey("backblaze", repo, "folder", prefix),
  queryFn: ({ signal }) => api.get("/api/backblaze/folder", { query: { prefix }, signal }),
  placeholderData: (before, last) => (isOneWay(String(last?.queryKey[3]), prefix) ? before : undefined),
});

export const coverageDrivesQuery = (repo: string) => queryOptions({
  queryKey: repoKey("backblaze", repo, "coverage-drives"),
  queryFn: ({ signal }) => api.get("/api/backblaze/excluded/drives", { signal }),
});

export const coverageQuery = (repo: string, prefix: string) => queryOptions({
  queryKey: repoKey("backblaze", repo, "coverage", prefix),
  queryFn: ({ signal }) => api.get("/api/backblaze/excluded/list", { query: { prefix }, signal }),
  placeholderData: (before, last) => (isOneWay(String(last?.queryKey[3]), prefix) ? before : undefined),
});

/** What Kopia backs up of the same folder. It takes longer, so the list doesn't wait for it. */
export const kopiaQuery = (repo: string, prefix: string) => queryOptions({
  queryKey: repoKey("backblaze", repo, "kopia", prefix),
  queryFn: ({ signal }) => api.fill.get("/api/backblaze/excluded/kopia-coverage", { query: { prefix }, signal }),
});

export const overviewQuery = (repo: string) => queryOptions({
  queryKey: repoKey("backblaze", repo, "overview"),
  queryFn: ({ signal }) => api.get("/api/backblaze/overview", { signal }),
});

export const statsQuery = (repo: string) => queryOptions({
  queryKey: repoKey("backblaze", repo, "stats"),
  queryFn: ({ signal }) => api.get("/api/backblaze/stats", { signal }),
});

export const churnQuery = (repo: string, ask: { top: number; depth: number; collapse: boolean }) => queryOptions({
  queryKey: repoKey("backblaze", repo, "churn", ask),
  queryFn: ({ signal }) => api.get("/api/backblaze/churn", { query: ask, signal }),
  placeholderData: (before) => before,
});

export const queueQuery = (repo: string, ask: { depth: number; collapse: boolean }) => queryOptions({
  queryKey: repoKey("backblaze", repo, "queue", ask),
  queryFn: ({ signal }) => api.get("/api/backblaze/queue", { query: ask, signal }),
  placeholderData: (before) => before,
});

export const sessionsQuery = (repo: string) => queryOptions({
  queryKey: repoKey("backblaze", repo, "sessions"),
  queryFn: ({ signal }) => api.get("/api/backblaze/sessions", { query: { limit: 500 }, signal }),
});

export const healthQuery = (repo: string) => queryOptions({
  queryKey: repoKey("backblaze", repo, "health"),
  queryFn: ({ signal }) => api.get("/api/backblaze/health", { signal }),
});

/** The folders files left the backup from on a day. */
export const leftQuery = (repo: string, day: string) => queryOptions({
  queryKey: repoKey("backblaze", repo, "left", day),
  queryFn: ({ signal }) => api.get("/api/backblaze/left", { query: { day }, signal }),
});

export const exclusionsQuery = (repo: string) => queryOptions({
  queryKey: repoKey("backblaze", repo, "exclusions"),
  queryFn: ({ signal }) => api.get("/api/backblaze/exclusions", { signal }),
});

export const namedQuery = (repo: string, name: string) => queryOptions({
  queryKey: repoKey("backblaze", repo, "named", name),
  queryFn: ({ signal }) => api.get("/api/backblaze/naming-gap", { query: { q: name }, signal }),
  enabled: name !== "",
  placeholderData: (before) => before,
});
