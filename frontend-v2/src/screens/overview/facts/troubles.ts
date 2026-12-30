import { engineQuery } from "@/data/engine";
import { type Freshness, freshnessQuery } from "@/data/freshness";
import { drivesStateQuery } from "@/data/drives";
import { type Job, jobsQuery, useSeenJobs, worthShowing } from "@/data/jobs";
import { useTabQuery } from "@/data/tabQuery";
import type { DashboardRow } from "@/screens/dashboard/data";
import { type FullDisk, fullDisks } from "./disks";
import type { BackupPlace } from "./places";

/** Something the user should know about or do. How it is worded is the page's business. */
export type Trouble =
  /** A drive that was always connected isn't any more. `places`: the repositories on it. `since`: when it was there last, in seconds. */
  | { kind: "gone"; drive: { id: string; path: string }; since: number; places: readonly BackupPlace[] }
  | { kind: "away"; place: BackupPlace; error: string }
  | { kind: "engine"; place: BackupPlace }
  | { kind: "late"; place: BackupPlace; rows: readonly DashboardRow[] }
  | { kind: "job"; job: Job }
  | { kind: "index"; place: BackupPlace; error: string }
  | { kind: "backblaze"; place: BackupPlace; error: string }
  /** Backblaze hasn't finished a backup for a while, or never has. */
  | { kind: "behind"; place: BackupPlace; last: number | null }
  /** No full maintenance for a week or longer. */
  | { kind: "maintenance"; place: BackupPlace; last: string | null }
  /** A disk with backups has hardly any room left. */
  | ({ kind: "full" } & FullDisk)
  | { kind: "paused"; until: number | null };

const STOPPED: ReadonlySet<string> = new Set(["blocked", "failed"]);
/** Backblaze backs up all the time, so a week without a finished backup is not normal. */
const BEHIND = 7 * 86_400_000;
export const isBehind = ({ kind, last }: BackupPlace, now: number): boolean => kind === "backblaze" && (last === null || now - last > BEHIND);

/** What is wrong, the worst first. `now` in milliseconds. */
export function useTroubles(places: readonly BackupPlace[], now: number): Trouble[] {
  const { data: pause } = useTabQuery({ ...engineQuery, select: (s) => s.pause });
  const { data: fresh = [] } = useTabQuery({ ...freshnessQuery, select: (s): readonly Freshness[] => s.repos });
  const { data: jobs = [] } = useTabQuery(jobsQuery);
  const { data: gone = [] } = useTabQuery({ ...drivesStateQuery, select: (s) => s.drives.flatMap(({ id, path, gone: since }) => (since === null ? [] : [{ drive: { id, path }, since }])) });
  const isOn = ({ where }: BackupPlace, { path }: { path: string }) => !!where?.toLowerCase().startsWith(path.toLowerCase());
  const seen = useSeenJobs();
  // Where a repository can't be reached, everything else about it follows from that.
  const here = places.filter((p) => p.away === null);
  const stopped = here.filter((p) => p.engine?.choice === "kopialens" && STOPPED.has(p.engine.state) && !p.engine.until_restart);
  const indexError = (p: BackupPlace) => fresh.find((f) => f.repo === p.id)?.error;
  return [
    // One line says both, that a drive is gone and that a repository went with it
    ...gone.map(({ drive, since }): Trouble => ({ kind: "gone", drive, since, places: places.filter((p) => p.away !== null && isOn(p, drive)) })),
    ...places.flatMap((place): Trouble[] => (place.away === null || gone.some(({ drive }) => isOn(place, drive)) ? [] : [{ kind: "away", place, error: place.away }])),
    ...stopped.map((place): Trouble => ({ kind: "engine", place })),
    // A folder is late because its backups are stopped or paused, which is said already.
    ...here.filter((p) => p.late.length && !stopped.includes(p) && !pause?.on && p.engine?.state !== "paused" && p.engine?.state !== "maintenance").map((place): Trouble => ({ kind: "late", place, rows: place.late })),
    ...worthShowing(jobs, seen, now).filter((j) => j.state !== "running").map((job): Trouble => ({ kind: "job", job })),
    ...here.flatMap((place): Trouble[] => {
      if (place.isLoading) return [];
      const isBackblaze = place.kind === "backblaze";
      const error = isBackblaze ? place.failed : indexError(place) ?? place.failed;
      if (error) return [{ kind: isBackblaze ? "backblaze" : "index", place, error }];
      return isBehind(place, now) ? [{ kind: "behind", place, last: place.last }] : [];
    }),
    ...fullDisks(here).map((disk): Trouble => ({ kind: "full", ...disk })),
    ...here.filter((p) => p.needsMaintenance).map((place): Trouble => ({ kind: "maintenance", place, last: place.maintenance?.last_full ?? null })),
    ...(pause?.on ? [{ kind: "paused", until: pause.until ?? null } as const] : []),
  ];
}
