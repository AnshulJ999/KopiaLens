import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import { repoKey } from "./areas";

export interface PolicySummary {
  own: boolean;
  /** "global", or the source it is inherited from. */
  from: string;
  manual?: boolean;
  /** Seconds. */
  interval?: number;
  times?: string[];
  cron?: string[];
  retention?: Record<string, number>;
  rules: number;
}

type Check = { ok: true; path: string; source: string; snapshots: number; policy: PolicySummary } | { ok: false; error: string };

/** Where a new snapshot of a path would go and which policy it would follow. */
export const newSnapshotQuery = (repo: string, path: string) => queryOptions({
  queryKey: repoKey("newSnapshot", repo, path),
  queryFn: ({ signal }) => api.get("/api/newsnap/check", { query: { repo, path }, signal }) as Promise<Check>,
  enabled: path !== "",
  staleTime: 0,
});

/** What there is of a source, before all of it is deleted. */
export const sourceQuery = (repo: string, source: string) => queryOptions({
  queryKey: repoKey("sources", repo, source),
  queryFn: ({ signal }) => api.get("/api/newsnap/source", { query: { repo, source }, signal }) as Promise<{ snapshots: number; pinned: number; has_policy: boolean }>,
  staleTime: 0,
});
