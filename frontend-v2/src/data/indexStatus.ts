import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { i18next } from "@/text/i18n";
import { appKey, repoKey } from "./areas";
import { queryClient } from "./client";
import { freshnessQuery } from "./freshness";

/** One repository's index: how much of it is read, and whether a run is going on. */
export type IndexStatus = Answer<"/api/index/status", "get">;

const WHILE_BUILDING = 3000;

export const indexStatusQuery = (repo: string) => queryOptions({
  queryKey: repoKey("indexStatus", repo),
  queryFn: ({ signal }) => api.get("/api/index/status", { query: { repo }, signal }),
  refetchInterval: ({ state }) => (state.data?.building ? WHILE_BUILDING : false),
});

/** The share that is done, when the run can honestly say it. */
export function percentDone({ progress, pct }: IndexStatus): number | null {
  const value = progress?.pct ?? pct;
  return value === null || value === undefined ? null : Math.round(Math.min(100, Math.max(0, value)));
}

/** Brings an index up to date. Throws with the reason when it can't start, for example while another repository is being read. */
export async function startIndex(repo: string): Promise<void> {
  const { started, reason } = await api.post("/api/index/build", undefined, { query: { repo } }) as { started?: boolean; reason?: string };
  if (started === false) throw new Error(i18next.t("shell:index.refused", { reason: reason ?? "" }));
  await Promise.all([
    queryClient.invalidateQueries({ queryKey: repoKey("indexStatus", repo) }),
    queryClient.invalidateQueries({ queryKey: freshnessQuery.queryKey }),
  ]);
}

/** Brings every index up to date, one after another, and says how many that are. */
export async function startAllIndexes(): Promise<number> {
  const { queued } = await api.post("/api/index/build-all");
  await Promise.all([freshnessQuery.queryKey, appKey("index-pending"), repoKey("indexStatus", queued[0] ?? "")].map((queryKey) => queryClient.invalidateQueries({ queryKey })));
  return queued.length;
}


