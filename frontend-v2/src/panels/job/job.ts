import { create } from "zustand";
import { api } from "@/api/client";
import { queryClient } from "@/data/client";
import { jobsQuery } from "@/data/jobs";
import { notifyWarning } from "@/ui/notice";

export const useOpenJob = create<{ id: string | null }>()(() => ({ id: null }));

/** Shows a job's progress, output and result. */
export const openJob = (id: string): void => useOpenJob.setState({ id });

export function closeJob(): void {
  useOpenJob.setState({ id: null });
  // The header's chip is the way back to it.
  void queryClient.invalidateQueries({ queryKey: jobsQuery.queryKey });
}

/**
 * Starts a job and shows it; `quiet` leaves it to the place it was started from to show how it goes.
 * Null when KopiaLens refused, which the user is told here.
 */
export async function startJob(
  kind: string, repo: string, params: Record<string, unknown>, label: string, { quiet = false }: { quiet?: boolean } = {},
): Promise<string | null> {
  try {
    const { job_id } = await api.post("/api/jobs/start", { kind, repo, params, label }) as { job_id: string };
    if (!quiet) openJob(job_id);
    void queryClient.invalidateQueries({ queryKey: jobsQuery.queryKey });
    return job_id;
  } catch (error) {
    notifyWarning((error as Error).message);
    return null;
  }
}
