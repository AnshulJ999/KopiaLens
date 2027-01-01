import { useQueries } from "@tanstack/react-query";
import { ApiError } from "@/api/client";
import { type AppState, appQuery, type Repo, type RepoKind, repoKind } from "@/data/app";
import { bzStatusQuery } from "@/data/backblaze";
import { engineQuery, type RepoEngine } from "@/data/engine";
import { type Freshness, freshnessQuery } from "@/data/freshness";
import { type Job, jobsQuery, percentOf } from "@/data/jobs";
import { keptStatsQuery as storageQuery, LATE_MAINTENANCE, type RepositoryStats } from "@/data/stats";
import { useFitted, useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { statsQuery as backblazeQuery } from "@/screens/backblaze/queries";
import { type DashboardRow, dashboardQuery } from "@/screens/dashboard/data";
import { lastWhole } from "@/screens/dashboard/stopped";

/** A repository's very first backup, while it runs. */
export interface FirstBackup {
  /** Folders that are done, of how many. */
  done: number;
  total: number;
  /** How far the only folder is, where that is known. */
  percent: number | null;
}

/** One place backups go to: a repository, or Backblaze. Every card reads this, so none of them asks for anything itself. */
export interface BackupPlace {
  id: string;
  name: string;
  kind: RepoKind;
  demo: boolean;
  /** Its folder, where it is one. */
  where: string | null;
  /** Who makes its backups; undefined while unknown and for Backblaze. */
  engine: RepoEngine | undefined;
  /** What is backed up there. Undefined where KopiaLens has no index of it. */
  sources: readonly DashboardRow[] | undefined;
  /** For Backblaze: how many drives, and what still has to be uploaded. */
  drives: number | null;
  uploading: { files: number; bytes: number } | null;
  /** Bytes it holds. */
  held: number | null;
  /** The disk it is on. */
  disk: { size: number; free: number } | null;
  /** When the last backup was finished and the next one is due, in milliseconds. */
  last: number | null;
  next: number | null;
  /** Sources whose backup should have started a while ago. */
  late: readonly DashboardRow[];
  isLoading: boolean;
  /** Why it can't be read. */
  failed: string | null;
  /** Why it can't be reached, in kopia's words: a drive that isn't connected, a computer that is off. */
  away: string | null;
  /** It has no index yet, so all that is known of its backups is kopia's own list. */
  isNew: boolean;
  first: FirstBackup | null;
  /** Bytes it grew by in seven days; undefined until a whole week was measured. */
  growth: number | undefined;
  /** Its sizes over time: [seconds since 1970, bytes]. */
  sizes: readonly (readonly number[])[];
  /** Undefined while unknown and for Backblaze. */
  maintenance: RepositoryStats["parsed"]["maintenance"];
  /** Full maintenance is overdue, by the server's judgement. */
  needsMaintenance: boolean;
  /** The last time all of it was checked from here; null for never, undefined while unknown and for Backblaze. */
  check: RepositoryStats["parsed"]["last_check"];
  /** When its index was last brought up to date, in milliseconds. */
  indexed: number | null;
}

/** A time as milliseconds, whichever way the server wrote it. */
export const ms = (time: string | number | null | undefined): number | null => {
  if (time === null || time === undefined || time === "" || time === "?") return null;
  const at = format.toDate(time).getTime();
  return Number.isNaN(at) ? null : at;
};
/** The latest of them. The page's clock ticks once a minute, so one that is ahead of it was just now. */
const latest = (times: readonly (number | null)[]): number | null => times.reduce<number | null>((a, b) => (b !== null && (a === null || b > a) ? b : a), null);
const soonest = (times: readonly (number | null)[], after: number): number | null => times.reduce<number | null>((a, b) => (b !== null && b > after && (a === null || b < a) ? b : a), null);

const before = (now: number, time: number | null): number | null => (time === null ? null : Math.min(time, now));

const reposOf = (state: AppState) => state.repos;

/** A backup that starts this much after its time is no reason to worry anyone yet: one that runs long holds up the next. */
const PATIENCE = 2 * 3_600_000;
export const isLate = ({ overdue, missed_at: missed }: DashboardRow, now: number): boolean => !!overdue && now - (ms(missed) ?? 0) > PATIENCE;

/** What kopia and the system say when a drive, a share or a server isn't there. */
const AWAY = /cannot access storage path|cannot find the (path|file|drive)|no such file or directory|no such host|network (name|path|is unreachable)|(device|drive) is not ready|connection (refused|reset|timed out)|i\/o timeout|will keep trying|host is down/i;

function firstOf(repo: string, jobs: readonly Job[]): FirstBackup | null {
  const own = jobs.filter((j) => j.kind === "snapshot_create" && j.repo === repo && !j.dry);
  const running = own.filter((j) => j.state === "running");
  const [only] = running;
  return only ? { done: own.length - running.length, total: own.length, percent: own.length === 1 ? percentOf(only) : null } : null;
}

const NO_JOBS: readonly Job[] = [];
const NO_NEWS: readonly Freshness[] = [];

/** Every place, in the order of the repository menu. `now`: for telling what is still to come. */
export function usePlaces(now: number): BackupPlace[] | undefined {
  const fit = useFitted();
  const { data: repos } = useTabQuery({ ...appQuery, select: reposOf });
  const { data: engines, isError: enginesFailed } = useTabQuery({ ...engineQuery, select: (s) => s.repos });
  const { data: fresh = NO_NEWS } = useTabQuery({ ...freshnessQuery, select: (s): readonly Freshness[] => s.repos });
  const { data: jobs = NO_JOBS } = useTabQuery(jobsQuery);
  const all: readonly Repo[] = repos ?? [];
  const indexed = all.filter((r) => repoKind(r) === "kopia");
  const sources = useQueries({ queries: indexed.map((r) => fit(dashboardQuery(r.id))) });
  const storage = useQueries({ queries: indexed.map((r) => fit(storageQuery(r.id))) });
  const backblaze = all.find((r) => repoKind(r) === "backblaze")?.id;
  const { data: bz, error: bzFailed } = useTabQuery({ ...bzStatusQuery(backblaze ?? ""), enabled: !!backblaze });
  const { data: bzStats, error: bzStatsFailed } = useTabQuery({ ...backblazeQuery(backblaze ?? ""), enabled: !!backblaze });
  if (!repos) return undefined;

  return repos.map((repo): BackupPlace => {
    const kind = repoKind(repo);
    const news = fresh.find((f) => f.repo === repo.id);
    const base = {
      id: repo.id, name: repo.name, kind, demo: !!repo.demo || !!repo.sample, where: repo.storage?.config?.path ?? null, isNew: false, first: null, away: null,
      growth: undefined, sizes: [], maintenance: undefined, needsMaintenance: false, check: undefined, indexed: ms(news?.last_index),
    };
    if (kind === "backblaze") {
      const left = bzStats?.remaining ?? bz?.remaining;
      const files = Number(left?.remaining_files ?? 0);
      return {
        ...base, engine: undefined, sources: undefined, drives: bz?.drives?.length ?? null,
        uploading: files > 0 ? { files, bytes: Number(left?.remaining_bytes ?? 0) } : null,
        // Only a backup that was finished counts: Backblaze also looks at the drives without one.
        held: bzStats?.grand_bytes ?? null, disk: null, last: ms(Number(bzStats?.last_completed.gmt_millis ?? 0) / 1000 || null), next: null,
        late: [], isLoading: (!bz && !bzFailed) || (!bzStats && !bzStatsFailed), failed: bzFailed?.message ?? bz?.last_error ?? bzStatsFailed?.message ?? null,
      };
    }
    const engine = engines?.find((e) => e.repo === repo.id);
    const at = indexed.indexOf(repo);
    const { data, error, isPending } = sources[at] ?? { data: undefined, error: null, isPending: false };
    const facts = storage[at]?.data?.parsed;
    const rows = data?.rows;
    const reason = error instanceof ApiError ? error.data.reason : undefined;
    const isNew = !data && reason === "not indexed";
    const said = news?.error ?? engine?.error ?? null;
    return {
      ...base, isNew, first: isNew ? firstOf(repo.id, jobs) : null, engine, sources: rows, drives: null, uploading: null, held: data?.union_total ?? null,
      disk: facts?.capacity && facts.available !== null && facts.available !== undefined ? { size: facts.capacity, free: facts.available } : null,
      growth: facts?.growth_7d, sizes: facts?.growth ?? [], maintenance: facts?.maintenance, check: facts?.last_check,
      needsMaintenance: !base.demo && !!storage[at]?.data?.health.some((h) => LATE_MAINTENANCE.has(h.id)),
      last: before(now, latest([...(rows ?? []).map((r) => ms(lastWhole(r))), ms(engine?.evidence?.last_snapshot)])),
      next: engine?.state === "paused" ? null : soonest([...(rows ?? []).map((r) => ms(r.next_snapshot)), ms(engine?.next)], now),
      late: base.demo ? [] : (rows ?? []).filter((r) => isLate(r, now)),
      isLoading: (kind === "kopia" && isPending) || (!engines && !enginesFailed), failed: isNew ? null : error?.message ?? null,
      away: reason === "listing failed" && AWAY.test(error?.message ?? "") ? error?.message ?? null : said !== null && AWAY.test(said) ? said : null,
    };
  });
}

/** What the page is about: the user's own backups. Sample data only as long as there is nothing else. */
export function countedOf(places: readonly BackupPlace[]): readonly BackupPlace[] {
  const own = places.filter((p) => !p.demo);
  return own.length ? own : places;
}
