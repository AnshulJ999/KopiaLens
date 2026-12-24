import { CheckCircle, CircleNotch, Info, Pause, Warning, X, XCircle } from "@phosphor-icons/react";
import { createContext, type ReactNode, use, useState } from "react";
import { useTranslation } from "react-i18next";
import { snapshotNow } from "@/actions/backups";
import { useBackupsLine } from "@/actions/backupsLine";
import { openTab } from "@/address/view";
import { resumeBackups } from "@/data/engine";
import { folderOf } from "@/data/owners";
import { useWhyOff } from "@/data/permissions";
import * as format from "@/format/format";
import { showIndexing } from "@/panels/indexing/Indexing";
import { openJob } from "@/panels/job/job";
import { showWhoRuns } from "@/panels/repository/WhoRuns";
import type { DashboardRow } from "@/screens/dashboard/data";
import { Button, IconButton } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { notify, notifyFailure } from "@/ui/notice";
import type { Alerts } from "./facts/dismissed";
import type { BackupPlace } from "./facts/places";
import type { Trouble } from "./facts/troubles";

const LINE = "flex items-center gap-3 border-t border-bd-soft px-3.5 py-2 text-sm phone:flex-wrap";

/** What ends an alert's line: a way to dismiss it, or to get it back. */
const Ending = createContext<{ is: "open" | "dismissed"; run: () => void } | null>(null);

/** One thing that is wrong, why, and the way to put it right. */
function Line({ tone, icon: Icon, text, more, children }: { tone: "danger" | "warn"; icon: typeof Warning; text: string; more?: string | null | undefined; children?: ReactNode }) {
  const { t } = useTranslation(["overview", "common"]);
  const end = use(Ending);
  const isGone = end?.is === "dismissed";
  return (
    <li className={LINE} data-testid={isGone ? "dismissed-alert" : "alert"}>
      <Icon size={17} className={cn("shrink-0", isGone ? "text-muted" : tone === "danger" ? "text-danger" : "text-warn")} />
      <span className={cn("min-w-0 flex-1 phone:basis-3/4", isGone && "text-muted")}><span className="font-medium break-words">{text}</span>{more && <span className="text-xs break-words text-muted"> {more}</span>}</span>
      {isGone ? <Button look="quiet" onClick={end.run}>{t("overview:dismissed.back")}</Button> : children}
      {end?.is === "open" && <IconButton icon={X} label={t("common:dismiss")} onClick={end.run} />}
    </li>
  );
}

function LateFolder({ place, row }: { place: BackupPlace; row: DashboardRow }) {
  const { t } = useTranslation("overview");
  const off = useWhyOff(place.id, "non_destructive");
  return (
    <Line tone="warn" icon={Warning} text={t("trouble.late", { folder: folderOf(row.source) })} more={row.missed_at && t("trouble.lateSince", { when: format.moment(row.missed_at), repo: place.name })}>
      <Button disabled={off !== null} title={off ?? undefined} onClick={() => void snapshotNow(place.id, row.source, false).catch(notifyFailure)}>{t("trouble.backUpNow")}</Button>
    </Line>
  );
}

function Stopped({ place }: { place: BackupPlace }) {
  const { t } = useTranslation(["overview", "backups"]);
  const line = useBackupsLine(place.id);
  return <Line tone="danger" icon={XCircle} text={t("overview:trouble.stopped", { repo: place.name })} more={place.engine?.error ?? line?.text}><Button onClick={() => showWhoRuns(place.id)}>{t("backups:whoRuns")}</Button></Line>;
}

function One({ trouble }: { trouble: Trouble }) {
  const { t } = useTranslation(["overview", "shell"]);
  switch (trouble.kind) {
    case "engine": return <Stopped place={trouble.place} />;
    case "late": {
      const [first] = trouble.rows;
      if (first && trouble.rows.length === 1) return <LateFolder place={trouble.place} row={first} />;
      return <Line tone="warn" icon={Warning} text={t("overview:trouble.lateMany", { count: trouble.rows.length, repo: trouble.place.name })}><Button onClick={() => openTab(trouble.place.id, "dashboard")}>{t("overview:trouble.show")}</Button></Line>;
    }
    case "job": return <Line tone="danger" icon={XCircle} text={t(trouble.job.state === "failed" ? "overview:trouble.jobFailed" : "overview:trouble.jobErrors", { job: trouble.job.kind_label })} more={trouble.job.label}><Button onClick={() => openJob(trouble.job.job_id)}>{t("overview:trouble.details")}</Button></Line>;
    case "index": return <Line tone="warn" icon={Warning} text={t("overview:trouble.index", { repo: trouble.place.name })} more={trouble.error}><Button onClick={() => showIndexing(trouble.place.id)}>{t("overview:trouble.details")}</Button></Line>;
    case "backblaze": return <Line tone="warn" icon={Warning} text={t("overview:trouble.backblaze")} more={trouble.error}><Button onClick={() => openTab(trouble.place.id, "dashboard")}>{t("overview:trouble.show")}</Button></Line>;
    case "paused": return (
      <Line tone="warn" icon={Pause} text={t("shell:chip.backupsPaused")} more={trouble.until ? t("overview:trouble.until", { when: format.moment(trouble.until) }) : null}>
        <Button onClick={() => void resumeBackups(null).then(() => notify(t("shell:chip.backupsResumed")), notifyFailure)}>{t("shell:chip.resume")}</Button>
      </Line>
    );
  }
}

const keyOf = (x: Trouble): string => (x.kind === "job" ? x.job.job_id : x.kind === "paused" ? x.kind : `${x.kind}${x.place.id}`);

/** The page's answer to "is everything fine?", and what to do where it isn't. `tools` stand at its end. */
export function Headline({ places, alerts, now, isRunning, tools }: { places: readonly BackupPlace[]; alerts: Alerts; now: number; /** A backup runs right now. */ isRunning: boolean; tools: ReactNode }) {
  const { t } = useTranslation("overview");
  const [showsGone, setShowsGone] = useState(false);
  const { open: troubles, dismissed } = alerts;
  const isLoading = alerts.isLoading || places.some((p) => p.isLoading);
  const last = Math.max(0, ...places.map((p) => p.last ?? 0));
  const next = Math.min(Infinity, ...places.map((p) => p.next ?? Infinity));
  const folders = places.reduce((sum, p) => sum + (p.sources?.length ?? 0), 0);
  // Nothing is judged before everything is known, so it never says one thing and then another.
  // While the very first ones run, nothing is up to date yet, though a small folder may be done.
  const isStart = isRunning && places.every((p) => p.isNew);
  const look = isLoading ? "loading" : troubles.length ? "trouble" : dismissed.length ? "dismissed" : last && !isStart ? "good" : "first";
  const says = {
    trouble: { icon: Warning, tone: "text-warn", title: t("trouble.title", { count: troubles.length }) },
    loading: { icon: CircleNotch, tone: "text-muted", title: t("looking") },
    // Never "all is well" over something that was only put aside.
    dismissed: { icon: CheckCircle, tone: "text-muted", title: t("dismissed.title") },
    good: { icon: CheckCircle, tone: "text-ok", title: t("good") },
    first: { icon: isRunning ? CircleNotch : Info, tone: "text-muted", title: t(isRunning ? "firstRuns" : "first") },
  }[look];
  const Icon = says.icon;
  const about = [folders > 0 && t("summary", { folders: t("folders", { count: folders }), places: t("places", { count: places.length }) }), last > 0 && t("last", { when: format.ago(last / 1000, now) }), next < Infinity && t("next", { when: format.ago(next / 1000, now) })];
  return (
    <section data-testid="headline" data-look={look} className={cn("rounded-lg border", look === "good" ? "border-ok-bd bg-ok-bg" : "border-bd bg-surface")}>
      <div className="flex flex-wrap items-center gap-3 px-3.5 py-3">
        <Icon size={24} weight={look === "good" ? "fill" : "regular"} className={cn("shrink-0", says.tone, (look === "loading" || (look === "first" && isRunning)) && "animate-spin")} />
        <div className="min-w-48 flex-1" aria-live="polite">
          <h1 className="text-base leading-snug font-semibold">{says.title}</h1>
          <p className="text-xs text-muted">{look === "first" ? t(isRunning ? "firstRunsNote" : "firstNote") : about.filter(Boolean).join(" · ")}
            {dismissed.length > 0 && !isLoading && <>{" · "}<button type="button" aria-expanded={showsGone} data-testid="show-dismissed" onClick={() => setShowsGone(!showsGone)} className="tap underline underline-offset-2 hover:text-fg">{t("dismissed.count", { count: dismissed.length })}</button></>}
          </p>
        </div>
        <div className="flex gap-2">{tools}</div>
      </div>
      {!isLoading && (
        <ul>
          {troubles.map((x) => <Ending key={keyOf(x)} value={{ is: "open", run: () => alerts.dismiss(x) }}><One trouble={x} /></Ending>)}
          {showsGone && dismissed.map((x) => <Ending key={`gone ${keyOf(x)}`} value={{ is: "dismissed", run: () => alerts.bringBack(x) }}><One trouble={x} /></Ending>)}
        </ul>
      )}
    </section>
  );
}
