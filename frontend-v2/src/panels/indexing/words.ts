import { useTranslation } from "react-i18next";
import { type IndexStatus, percentDone } from "@/data/indexStatus";
import { useSourceName } from "@/data/owners";
import * as format from "@/format/format";
import { useNow } from "@/look/now";

/** The steps of a run, by the names the worker reports. */
export const STAGES = ["index", "dashboard", "analysis", "churn", "folders", "policies", "policy_prices", "ignore_files", "rank_paths", "next_snapshots"] as const;
export type Stage = (typeof STAGES)[number];

/** What the worker is doing inside a step. */
const PHASES = {
  "tree sync": "reading", "seeding the tree": "oldCache", "merging the read": "merging", "rebuilding sources": "rebuilding", maps: "sizes", sources: "history", writing: "saving",
} as const;
const isPhase = (name: string): name is keyof typeof PHASES => name in PHASES;

type Progress = NonNullable<IndexStatus["progress"]>;
type Sync = NonNullable<Progress["sync"]>;

/** A time that never breaks in the middle: "4 m 37 s". */
const lasting = (seconds: number): string => format.duration(seconds).replaceAll(" ", "\u00a0");

const A_MINUTE = 60;
/** A read that has said nothing for this long is worth a second look. */
const LONG_SILENCE = 300;
const JUST_NOW = 10;

/** Folders a minute in this run. Unknown in its first minute, when it would only mislead. */
function paceOf({ since, at, read, read0 }: Sync): number | null {
  const seconds = at - since;
  const done = read - (read0 || 0);
  return since && seconds >= A_MINUTE && done > 0 ? done / (seconds / A_MINUTE) : null;
}

/** Everything the indexing panel says about a run. What the server leaves out is left out here too. */
export function useIndexWords(repo: string, status: IndexStatus | undefined) {
  const { t } = useTranslation("indexing");
  const sourceName = useSourceName(repo);
  const now = useNow(1000);
  const progress = status?.progress;
  const sync = progress?.sync;
  const folders = progress?.estimate && !progress.estimate.exact ? progress.estimate.folders : undefined;
  const [low = 0, high = 0] = folders ?? [];

  const reading = (read: Sync): string[] => {
    if (read.waiting_since) return [t("waiting", { when: format.time(read.waiting_since, true).shown })];
    if (read.pieces) return [t("pieces", { done: format.count(read.pieces_read ?? 0), all: format.count(read.pieces) })];
    const said = t(high ? "foldersOf" : "folders", { count: read.read, shown: format.count(read.read), low: format.count(low), high: format.count(high) });
    const pace = paceOf(read);
    if (pace === null) return [said];
    const speed = t("pace", { count: Math.round(pace), shown: format.count(Math.round(pace)) });
    if (read.read >= high) return [said, speed];
    const [least, most] = [Math.max(0, low - read.read) / pace * A_MINUTE, (high - read.read) / pace * A_MINUTE];
    const left = least < A_MINUTE ? t("under", { time: lasting(Math.max(most, A_MINUTE)) }) : t("between", { from: lasting(least), to: lasting(most) });
    return [said, `${speed}, ${left}`];
  };

  const detail = !progress ? [] : [
    ...(progress.phase ? [isPhase(progress.phase) ? t(`phases.${PHASES[progress.phase]}`) : progress.phase] : []),
    ...(sync ? reading(sync) : []),
    ...(progress.seed?.total ? [t("oldCache", { done: format.count(progress.seed.done), all: format.count(progress.seed.total) })] : []),
    ...(progress.current_source ? [sourceName(progress.current_source)] : []),
  ];

  const counts = () => {
    if (!status) return "";
    const { building, never_indexed: never, indexed_snapshots: done = 0, snapshots: all = 0 } = status;
    if (!building && never) return t("never");
    const pct = percentDone(status);
    return [t(building ? "counts" : "indexed", { done: format.count(done), all: format.count(all), count: all }), ...(building && pct !== null ? [`${pct}%`] : [])].join(" · ");
  };

  const silent = sync?.at ? Math.max(0, now / 1000 - sync.at) : null;
  const left = progress?.eta_seconds;
  return {
    detail: detail.join(" · "),
    counts: counts(),
    left: left && left > 0 ? t("left", { time: format.duration(left) }) : "",
    /** When kopia last answered while the folders are read. */
    lastRead: silent === null ? null : { text: silent < JUST_NOW ? t("lastRead.now") : t("lastRead.ago", { time: format.duration(silent) }), isLong: silent > LONG_SILENCE },
  };
}
