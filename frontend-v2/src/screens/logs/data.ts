import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { appKey } from "@/data/areas";

export type AuditRecord = Answer<"/api/audit", "get">["records"][number];
export type PastJob = Answer<"/api/jobs/list", "get">["jobs"][number];
export type IndexRun = Answer<"/api/index/runs", "get">["runs"][number];
export type LogRecord = Answer<"/api/logs/app", "get">["records"][number];

export const VIEWS = ["audit", "activity", "indexing", "app", "notices"] as const;
export type View = (typeof VIEWS)[number];
/** What the tab's address can say. `of`: the repository the first three are about. */
export const LOGS = { view: "audit", of: "", level: "info", file: "app" };

export const GROUPS = ["changes", "snapshots", "previews", "failed"] as const;
export type Group = (typeof GROUPS)[number];
export const LEVELS = ["debug", "info", "warning", "error"] as const;

const RECORDS = 500;
const RUNS = 200;

/** Whatever is looked at is read again each time: a log is only of use when it is current. */
const fresh = { staleTime: 0 } as const;

export const auditQuery = (repo: string, groups: readonly Group[]) => queryOptions({
  ...fresh,
  queryKey: appKey("logs", "audit", repo, groups),
  queryFn: ({ signal }) => api.get("/api/audit", { query: { limit: RECORDS, groups: groups.join(","), repo: repo || undefined }, signal }),
});
export const pastJobsQuery = queryOptions({
  ...fresh,
  queryKey: appKey("logs", "activity"),
  queryFn: async ({ signal }) => (await api.get("/api/jobs/list", { signal })).jobs,
});
export const indexRunsQuery = queryOptions({
  ...fresh,
  queryKey: appKey("logs", "indexing"),
  queryFn: async ({ signal }) => (await api.get("/api/index/runs", { query: { limit: RUNS }, signal })).runs,
});
export const appLogQuery = (file: string, level: string) => queryOptions({
  ...fresh,
  queryKey: appKey("logs", "app", file, level),
  queryFn: ({ signal }) => api.get("/api/logs/app", { query: { limit: RECORDS, file, level }, signal }),
});
