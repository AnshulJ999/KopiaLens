import { useQueries } from "@tanstack/react-query";
import { ApiError } from "@/api/client";
import { type AppState, appQuery, type Repo, type RepoKind, repoKind } from "@/data/app";
import { bzStatusQuery } from "@/data/backblaze";
import { engineQuery, type RepoEngine } from "@/data/engine";
import { statsQuery as storageQuery } from "@/data/stats";
import { useFitted, useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { statsQuery as backblazeQuery } from "@/screens/backblaze/queries";
import { type DashboardRow, dashboardQuery } from "@/screens/dashboard/data";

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
  /** When the last backup was made and the next one is due, in milliseconds. */
  last: number | null;
  next: number | null;
  /** Sources whose backup should have started a while ago. */
  late: readonly DashboardRow[];
  isLoading: boolean;
  failed: string | null;
  /** It has no index yet, so all that is known of its backups is kopia's own list. */
  isNew: boolean;
}

const ms = (time: string | number | null | undefined): number | null => {
  if (time === null || time === undefined || time === "" || time === "?") return null;
  const at = format.toDate(time).getTime();
  return Number.isNaN(at) ? null : at;
};
/** The latest of them. The page's clock ticks once a minute, so one that is ahead of it was just now. */
const latest = (times: readonly (number | null)[]): number | null => times.reduce<number | null>((a, b) => (b !== null && (a === null || b > a) ? b : a), null);
const soonest = (times: readonly (number | null)[], after: number): number | null => times.reduce<number | null>((a, b) => (b !== null && b > after && (a === null || b < a) ? b : a), null);

const before = (now: number, time: number | null): number | null => (time === null ? null : Math.min(time, now));

const reposOf = (state: AppState) => ({ repos: state.repos, hideLate: state.settings.kopialens?.hide_overdue === true });

/** A backup that starts this much after its time is no reason to worry anyone yet: one that runs long holds up the next. */
const PATIENCE = 2 * 3_600_000;
const isLate = ({ overdue, missed_at: missed }: DashboardRow, now: number): boolean => !!overdue && now - (ms(missed) ?? 0) > PATIENCE;

/** Every place, in the order of the repository menu. `now`: for telling what is still to come. */
export function usePlaces(now: number): BackupPlace[] | undefined {
  const fit = useFitted();
  const { data: app } = useTabQuery({ ...appQuery, select: reposOf });
  const { data: engines, isError: enginesFailed } = useTabQuery({ ...engineQuery, select: (s) => s.repos });
  const repos: readonly Repo[] = app?.repos ?? [];
  const indexed = repos.filter((r) => repoKind(r) === "kopia");
  const sources = useQueries({ queries: indexed.map((r) => fit(dashboardQuery(r.id))) });
  const storage = useQueries({ queries: indexed.map((r) => fit(storageQuery(r.id))) });
  const backblaze = repos.find((r) => repoKind(r) === "backblaze")?.id;
  const { data: bz, error: bzFailed } = useTabQuery({ ...bzStatusQuery(backblaze ?? ""), enabled: !!backblaze });
  const { data: bzStats } = useTabQuery({ ...backblazeQuery(backblaze ?? ""), enabled: !!backblaze });
  if (!app) return undefined;

  return repos.map((repo): BackupPlace => {
    const kind = repoKind(repo);
    const base = { id: repo.id, name: repo.name, kind, demo: !!repo.demo, where: repo.storage?.config?.path ?? null, isNew: false };
    if (kind === "backblaze") {
      const left = bzStats?.remaining ?? bz?.remaining;
      const files = Number(left?.remaining_files ?? 0);
      return {
        ...base, engine: undefined, sources: undefined, drives: bz?.drives?.length ?? null,
        uploading: files > 0 ? { files, bytes: Number(left?.remaining_bytes ?? 0) } : null,
        held: bzStats?.grand_bytes ?? null, disk: null, last: ms(Number(bzStats?.last_completed.gmt_millis ?? 0) / 1000 || bz?.last_scan), next: null,
        late: [], isLoading: !bz && !bzFailed, failed: bzFailed?.message ?? bz?.last_error ?? null,
      };
    }
    const engine = engines?.find((e) => e.repo === repo.id);
    const at = indexed.indexOf(repo);
    const { data, error, isPending } = sources[at] ?? { data: undefined, error: null, isPending: false };
    const facts = storage[at]?.data?.parsed;
    const rows = data?.rows;
    const isNew = !data && error instanceof ApiError && error.data.reason === "not indexed";
    return {
      ...base, isNew, engine, sources: rows, drives: null, uploading: null, held: data?.union_total ?? null,
      disk: facts?.capacity && facts.available !== null && facts.available !== undefined ? { size: facts.capacity, free: facts.available } : null,
      last: before(now, latest([...(rows ?? []).map((r) => ms(r.last_time)), ms(engine?.evidence?.last_snapshot)])),
      next: engine?.state === "paused" ? null : soonest([...(rows ?? []).map((r) => ms(r.next_snapshot)), ms(engine?.next)], now),
      late: app.hideLate || repo.demo ? [] : (rows ?? []).filter((r) => isLate(r, now)),
      isLoading: (kind === "kopia" && isPending) || (!engines && !enginesFailed), failed: isNew ? null : error?.message ?? null,
    };
  });
}
