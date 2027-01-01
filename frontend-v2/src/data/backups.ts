import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import { repoKey } from "./areas";
import { type BackupPause, engineQuery, type RepoEngine } from "./engine";
import { queryClient } from "./client";

/** What the kopia server KopiaLens runs says about one folder. */
export interface FolderBackup {
  source: string;
  /** kopia's own word: IDLE, PENDING, UPLOADING. */
  status: string;
  next?: string | null;
  paused?: BackupPause | null;
  progress?: { hashedBytes?: number; cachedBytes?: number; estimatedBytes?: number; directory?: string } | null;
}

export const isBusy = (b: FolderBackup | undefined): boolean => b?.status === "UPLOADING" || b?.status === "PENDING";

/** KopiaLens makes this repository's backups, and can right now. */
export const runsHere = (engine: RepoEngine | undefined): boolean => engine?.state === "running";

const BUSY = 3_000;
const QUIET = 10_000;

/** Every folder's backup as it is right now. Only where KopiaLens makes them. */
export const folderBackupsQuery = (repo: string, on: boolean) => queryOptions({
  queryKey: repoKey("engine", repo, "folders"),
  queryFn: async ({ signal }) => (await api.get("/api/engine/sources", { query: { repo }, signal }) as { sources?: FolderBackup[] }).sources ?? [],
  enabled: on,
  staleTime: 0,
  refetchInterval: ({ state }) => (state.data?.some(isBusy) ? BUSY : QUIET),
});

export const lookAgain = (repo: string, after = 800): void => void setTimeout(() => {
  void queryClient.invalidateQueries({ queryKey: repoKey("engine", repo) });
  void queryClient.invalidateQueries({ queryKey: engineQuery.queryKey });
}, after);

/** For how long backups can be paused, in hours; 0 is until someone resumes them. */
export const PAUSES = [1, 4, 12, 24, 72, 168, 0] as const;

export async function pauseBackups(repo: string | null, hours: number): Promise<void> {
  await api.post("/api/engine/pause", { repo, hours });
  await queryClient.invalidateQueries({ queryKey: engineQuery.queryKey });
}
export const pauseFolder = (repo: string, source: string, hours: number) => api.post("/api/engine/source-pause", { repo, source, hours }).then(() => lookAgain(repo));
export const resumeFolder = (repo: string, source: string) => api.post("/api/engine/source-resume", { repo, source }).then(() => lookAgain(repo));
export const stopFolder = (repo: string, source: string) => api.post("/api/engine/cancel", { repo, source }).then(() => lookAgain(repo, 1000));
