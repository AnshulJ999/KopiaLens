import { useQuery } from "@tanstack/react-query";
import { indexStatusQuery } from "./indexStatus";
import { jobsQuery, pendingQuery } from "./jobs";

/** Seconds after the first backup in which its index is on its way, whatever was heard about that so far. */
const SOON = 60;

/**
 * A new repository has no index, and nobody has to do anything about that: it is still empty, its first
 * backup runs, or its first index is about to start. Null for any other repository.
 */
export function useWhyNew(repo: string): "empty" | "backup" | "index" | null {
  const { data: status } = useQuery(indexStatusQuery(repo));
  const isNew = !!status?.never_indexed && !status.building;
  const { data: isBackingUp = false } = useQuery({ ...jobsQuery, enabled: isNew, select: (jobs) => jobs.some((j) => j.repo === repo && j.kind === "snapshot_create" && j.state === "running") });
  const { data: isNext = false } = useQuery({ ...pendingQuery, enabled: isNew, select: (all) => all.some((p) => p.repo === repo) });
  const { data: isMade = false } = useQuery({ ...jobsQuery, enabled: isNew, select: (jobs) => jobs.some((j) => j.repo === repo && j.kind === "snapshot_create" && j.state === "done" && !j.dry && Date.now() / 1000 - (j.finished ?? 0) < SOON) });
  if (!isNew) return null;
  return isBackingUp ? "backup" : isNext || isMade ? "index" : status.snapshots === 0 ? "empty" : null;
}
export const useStartsByItself = (repo: string): boolean => useWhyNew(repo) !== null;
