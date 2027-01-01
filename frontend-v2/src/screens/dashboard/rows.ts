import { startingKey, useStarting } from "@/actions/backups";
import { appQuery } from "@/data/app";
import { type FolderBackup, folderBackupsQuery, runsHere } from "@/data/backups";
import { useDismissed } from "@/data/dismissed";
import { engineQuery, type RepoEngine } from "@/data/engine";
import { type Job, jobsQuery } from "@/data/jobs";
import { folderOf, type OwnerFilter } from "@/data/owners";
import { useTabQuery } from "@/data/tabQuery";
import { useDesign } from "@/look/design";
import type { DashboardRow } from "./data";
import { stoppedName } from "./stopped";

/** A folder's figures together with what is going on with it now. */
export interface SourceRow extends DashboardRow {
  repo: string;
  /** What KopiaLens's own kopia server says, where it makes the backups. */
  live: FolderBackup | undefined;
  /** The same as a job, where that server isn't used. */
  job: Job | undefined;
  /** "Snapshot now" was clicked and hasn't been answered yet. */
  starting: boolean;
  engine: RepoEngine | undefined;
  hideOverdue: boolean;
  /** Its last backup was stopped, and the user has dismissed that. */
  isPutAside: boolean;
  /** How a running backup is written, while the ways are being compared. */
  running: RunningAs;
}
/** The two sets of columns, each of which the user can arrange. */
export type SourcesView = "simple" | "advanced";
export type RunningAs = "circle" | "words" | "short";
/** The same for a backup that didn't start on time. */
export type OverdueAs = "word" | "clock" | "greyclock" | "warning" | "redwarning";

/** The rows the table shows. */
export function useRows(repo: string, rows: readonly DashboardRow[] | undefined, { matches }: OwnerFilter): SourceRow[] {
  const { data: engine } = useTabQuery({ ...engineQuery, select: (s) => s.repos.find((r) => r.repo === repo) });
  const { data: live = [] } = useTabQuery(folderBackupsQuery(repo, runsHere(engine)));
  const { data: jobs = [] } = useTabQuery({
    ...jobsQuery, select: (all) => all.filter((j) => j.repo === repo && j.kind === "snapshot_create" && j.state === "running"),
  });
  const { data: hideOverdue = false } = useTabQuery({ ...appQuery, select: (s) => s.settings.kopialens?.hide_overdue === true });
  const starting = useStarting((s) => s.sources);
  const running = useDesign<RunningAs>("running", "circle");
  const { isDismissed } = useDismissed();
  const bySource = new Map(runsHere(engine) ? live.map((l) => [l.source, l]) : []);
  return (rows ?? []).filter((r) => matches(r.source)).map((r) => ({
    ...r, repo, engine, hideOverdue, running,
    live: bySource.get(r.source),
    job: jobs.find((j) => j.label === folderOf(r.source)),
    starting: starting.has(startingKey(repo, r.source)),
    isPutAside: isDismissed(stoppedName({ ...r, repo }) ?? ""),
  }));
}
