import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { i18next } from "@/text/i18n";
import { notifyFailure, notifyWarning } from "@/ui/notice";
import { repoKey } from "./areas";
import { queryClient } from "./client";
import { EVERY_SOURCE } from "./owners";

export type SnapshotList = Answer<"/api/snapshots", "get">;
export type Snapshot = SnapshotList["snapshots"][number];

const ONE = 4000;
const ALL = 5000;

/** The snapshots of a source, or of all of them, with the space figures there are. While those are worked out, it asks again. */
export const snapshotListQuery = (repo: string, source: string) => queryOptions({
  queryKey: repoKey("snapshots", repo, "list", source),
  queryFn: ({ signal }) => api.get("/api/snapshots", { query: { repo, source }, signal }),
  refetchInterval: ({ state }) => (state.data?.analyzing ? ONE : false),
});
export const reloadSnapshots = (repo: string): Promise<void> => queryClient.invalidateQueries({ queryKey: repoKey("snapshots", repo, "list") });

/** Whether every source of a repository is being analyzed. Once that is over, the lists load again. */
export const analysisQuery = (repo: string) => queryOptions({
  queryKey: repoKey("snapshots", repo, "analysis"),
  queryFn: async ({ signal, queryKey }) => {
    const before = queryClient.getQueryData<Answer<"/api/snapshots/analyze-status", "get">>(queryKey);
    const now = await api.get("/api/snapshots/analyze-status", { query: { repo }, signal });
    if (before?.analyzing_all && !now.analyzing_all) {
      void reloadSnapshots(repo);
      if (now.last_run?.saved === false) notifyWarning(i18next.t("snapshots:analysis.notSaved"));
    }
    return now;
  },
  refetchInterval: ({ state }) => (state.data?.analyzing_all ? ALL : false),
});

/** Works out what each snapshot added and what deleting it gives back: for one source, or for all of them. */
export async function analyze(repo: string, source: string): Promise<void> {
  try {
    if (source !== EVERY_SOURCE) {
      await api.post("/api/snapshots/analyze", undefined, { query: { repo, source, reclaim: true } });
      return await queryClient.invalidateQueries({ queryKey: snapshotListQuery(repo, source).queryKey });
    }
    const { started } = await api.post("/api/snapshots/analyze-all", undefined, { query: { repo, reclaim: true } });
    const { analyzing_all: running } = await queryClient.fetchQuery({ ...analysisQuery(repo), staleTime: 0 });
    // Refused although nothing runs: an index update has the repository.
    if (!started && !running) notifyWarning(i18next.t("snapshots:analysis.indexing"));
  } catch (error) {
    notifyFailure(error);
  }
}
