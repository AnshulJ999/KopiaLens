import { CheckCircle, Circle, CircleNotch, Clock } from "@phosphor-icons/react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { jobsQuery } from "@/data/jobs";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { useDesign } from "@/look/design";
import { showDocs } from "@/panels/help/openDocs";
import { startTour } from "@/panels/help/startTour";
import { showAddRepository } from "@/panels/repository/open";
import { openNewBackup } from "@/screens/newbackup/open";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { Bar } from "@/ui/parts";
import { useKeptLayout } from "@/ui/table/layouts";
import { Whole } from "@/ui/Whole";
import type { BackupPlace, FirstBackup } from "./facts/places";
import { START_LIST, type StartList } from "./startList";

const SIGNS = { done: [CheckCircle, "text-ok"], running: [CircleNotch, "animate-spin text-muted"], waiting: [Clock, "text-muted"], open: [Circle, "text-muted"] } as const;

function Item({ sign, name, about, bar, children }: { sign: keyof typeof SIGNS; name: string; about: string; bar?: number | null; children?: ReactNode }) {
  const [Icon, look] = SIGNS[sign];
  return (
    <li data-state={sign} className="flex items-center gap-3 border-b border-bd-soft px-3 py-2 text-sm last:border-b-0 phone:flex-wrap">
      <Icon size={17} weight={sign === "done" ? "fill" : "regular"} className={cn("shrink-0", look)} />
      <span className="min-w-0 flex-1">
        <span className={cn("font-medium", sign === "done" && "text-muted")}>{name}</span> <Whole className="text-xs text-muted">{about}</Whole>
        {bar !== undefined && <span className="mt-1.5 block max-w-md"><Bar value={bar} label={name} /></span>}
      </span>
      {sign !== "done" && children}
    </li>
  );
}

const shareOf = ({ done, total, percent }: FirstBackup): number | null => (total > 1 ? Math.round(done / total * 100) : percent);

/** What someone new to backups can do next, after setup. Each line is ticked by what is really there. */
export function GettingStarted({ places, now }: { places: readonly BackupPlace[]; now: number }) {
  const { t } = useTranslation("overview");
  const [list, keep] = useKeptLayout<StartList>(START_LIST);
  const isWanted = useDesign<"both" | "list" | "tour">("suend", "both") !== "tour";
  const { data: hasRestored = false } = useTabQuery({ ...jobsQuery, select: (jobs) => jobs.some((j) => j.kind === "restore" && j.state === "done") });
  const place = places.find((p) => p.id === list?.repo);
  if (!place || !isWanted) return null;
  const { first, last, next } = place;
  const backup = first
    ? <Item sign="running" name={t("start.backup")} about={first.total > 1 ? t("start.folders", { done: first.done, count: first.total }) : first.percent === null ? t("start.running") : t("start.percent", { percent: first.percent })} bar={shareOf(first)} />
    : last !== null ? <Item sign="done" name={t("start.backedUp")} about={format.ago(last / 1000, now)} />
      : next !== null ? <Item sign="waiting" name={t("start.backup")} about={t("start.planned", { when: format.ago(next / 1000, now) })} />
        : <Item sign="open" name={t("start.make")} about={t("start.makeAbout")}><Button onClick={() => openNewBackup(place.id)}>{t("start.setUp")}</Button></Item>;
  return (
    <section data-testid="getting-started" aria-label={t("start.title")} className="rounded-lg border border-bd bg-surface">
      <header className="flex items-center gap-2 px-3.5 pt-2.5"><h2 className="flex-1 text-sm font-semibold">{t("start.title")}</h2><Button look="quiet" data-testid="start-hide" onClick={() => keep(() => null)}>{t("start.hide")}</Button></header>
      <div className="px-3.5 pt-1.5 pb-3.5">
        <ul className="rounded-md border border-bd">
          <Item sign="done" name={t("start.place")} about={place.where ?? place.name} />
          {backup}
          <Item sign={hasRestored ? "done" : "open"} name={t("start.restore")} about={t("start.restoreAbout")}><Button onClick={() => showDocs("guide-restore-files")}>{t("start.showMe")}</Button></Item>
          <Item sign={places.length > 1 ? "done" : "open"} name={t("start.second")} about={t("start.secondAbout")}><Button onClick={showAddRepository}>{t("start.add")}</Button></Item>
          <Item sign="open" name={t("start.look")} about={t("start.lookAbout")}><Button onClick={startTour}>{t("start.tour")}</Button></Item>
        </ul>
      </div>
    </section>
  );
}
