import { engineQuery } from "@/data/engine";
import { type Freshness, freshnessQuery } from "@/data/freshness";
import { type Job, jobsQuery, useSeenJobs, worthShowing } from "@/data/jobs";
import { useTabQuery } from "@/data/tabQuery";
import type { DashboardRow } from "@/screens/dashboard/data";
import type { BackupPlace } from "./places";

/** Something the user should know about or do. How it is worded is the page's business. */
export type Trouble =
  | { kind: "engine"; place: BackupPlace }
  | { kind: "late"; place: BackupPlace; rows: readonly DashboardRow[] }
  | { kind: "job"; job: Job }
  | { kind: "index"; place: BackupPlace; error: string }
  | { kind: "backblaze"; place: BackupPlace; error: string }
  | { kind: "paused"; until: number | null };

const STOPPED: ReadonlySet<string> = new Set(["blocked", "failed"]);

/** What is wrong, the worst first. `now` in milliseconds. */
export function useTroubles(places: readonly BackupPlace[], now: number): Trouble[] {
  const { data: pause } = useTabQuery({ ...engineQuery, select: (s) => s.pause });
  const { data: fresh = [] } = useTabQuery({ ...freshnessQuery, select: (s): readonly Freshness[] => s.repos });
  const { data: jobs = [] } = useTabQuery(jobsQuery);
  const seen = useSeenJobs();
  const stopped = places.filter((p) => p.engine?.choice === "kopialens" && STOPPED.has(p.engine.state) && !p.engine.until_restart);
  const indexError = (p: BackupPlace) => fresh.find((f) => f.repo === p.id)?.error;
  return [
    ...stopped.map((place): Trouble => ({ kind: "engine", place })),
    // A folder is late because its backups are stopped or paused, which is said already.
    ...places.filter((p) => p.late.length && !stopped.includes(p) && !pause?.on && p.engine?.state !== "paused" && p.engine?.state !== "maintenance").map((place): Trouble => ({ kind: "late", place, rows: place.late })),
    ...worthShowing(jobs, seen, now).filter((j) => j.state !== "running").map((job): Trouble => ({ kind: "job", job })),
    ...places.flatMap((place): Trouble[] => {
      const error = place.kind === "backblaze" ? place.failed : indexError(place);
      return error ? [{ kind: place.kind === "backblaze" ? "backblaze" : "index", place, error }] : [];
    }),
    ...(pause?.on ? [{ kind: "paused", until: pause.until ?? null } as const] : []),
  ];
}
