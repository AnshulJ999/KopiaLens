import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { repoKey } from "@/data/areas";

export type PrunePlan = Extract<Answer<"/api/prune/plan", "post">, { found: true }>;
export type PruneRow = PrunePlan["rows"][number];

export const pruneQuery = (repo: string, path: string, source: string | null) => queryOptions({
  queryKey: repoKey("snapshots", repo, "prune", path, source),
  queryFn: ({ signal }) => api.post("/api/prune/plan", { repo, full_path: path, source }, { signal }),
  staleTime: 0,
  gcTime: 0, // the plan has a token that runs out
});
/** What removing these rows together frees. */
export const priceQuery = (repo: string, token: string, remove: readonly number[]) => queryOptions({
  queryKey: repoKey("snapshots", repo, "prune-price", token, remove),
  queryFn: ({ signal }) => api.post("/api/prune/price", { token, remove: [...remove] }, { signal }),
  enabled: remove.length > 0,
});
