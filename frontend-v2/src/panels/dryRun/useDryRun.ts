import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { api } from "@/api/client";
import { type FollowedJob, jobQuery } from "@/data/jobs";
import { i18next } from "@/text/i18n";

/** A job that deletes something, as it is started for real; the dry run is the same one with `dry`. */
export interface DeleteJob {
  kind: "remove_files" | "prune_versions" | "snapshot_delete";
  params: Record<string, unknown>;
}

export interface DryRun {
  job: FollowedJob | undefined;
  running: boolean;
  /** It went through, and nothing has changed since. */
  checked: boolean;
  error: string;
  start: (job: DeleteJob) => void;
  stop: () => void;
}

/**
 * kopia's own dry run of a delete, followed where the delete is prepared. `about` is everything the
 * delete depends on: once that changes, the result no longer describes it and is gone.
 */
export function useDryRun(repo: string, about: string): DryRun {
  const [asked, setAsked] = useState<{ about: string; id: string; error: string; stopping: boolean } | null>(null);
  const mine = asked?.about === about ? asked : null;
  const { data: job } = useQuery({ ...jobQuery(mine?.id ?? ""), enabled: !!mine?.id });
  const running = !!mine && !mine.error && (!job || job.state === "running");
  const change = (part: Partial<NonNullable<typeof asked>>) => setAsked((a) => (a?.about === about ? { ...a, ...part } : a));
  const start = ({ kind, params }: DeleteJob) => {
    if (running) return;
    setAsked({ about, id: "", error: "", stopping: false });
    api.post("/api/jobs/start", { kind, repo, params: { ...params, dry: true } })
      .then((started) => change({ id: (started as { job_id: string }).job_id }), (error: Error) => change({ error: error.message }));
  };
  const stop = () => {
    if (!mine?.id || mine.stopping) return;
    change({ stopping: true });
    api.post("/api/jobs/stop", { job_id: mine.id }).catch((error: Error) => change({ stopping: false, error: error.message }));
  };
  const failed = job?.state === "stopped" ? i18next.t("remove:dry.stopped") : job && job.state !== "running" && (job.state === "failed" || !!job.rc) ? job.error || i18next.t("remove:dry.failed") : "";
  return { job, running, checked: !!job && job.state === "done" && !job.rc, error: mine?.error || failed, start, stop };
}
