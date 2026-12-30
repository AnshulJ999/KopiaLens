import { CheckCircle, CircleNotch, FileDashed, HardDrives, Info, Pause, Plugs, Warning, Wrench, X, XCircle } from "@phosphor-icons/react";
import { createContext, type ReactNode, use, useState } from "react";
import { useTranslation } from "react-i18next";
import { snapshotNow } from "@/actions/backups";
import { useBackupsLine } from "@/actions/backupsLine";
import { openTab } from "@/address/view";
import { resumeBackups } from "@/data/engine";
import { folderOf } from "@/data/owners";
import { useWhyOff } from "@/data/permissions";
import * as format from "@/format/format";
import { useDesign } from "@/look/design";
import { showIndexing } from "@/panels/indexing/Indexing";
import { openJob } from "@/panels/job/job";
import { showMaintenance } from "@/panels/maintenance/Maintenance";
import { showWhoRuns } from "@/panels/repository/WhoRuns";
import type { DashboardRow } from "@/screens/dashboard/data";
import { driveName, openTool } from "@/screens/tools/data";
import { Button, IconButton } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { Fold } from "@/ui/Fold";
import { notify, notifyFailure } from "@/ui/notice";
import { useFirstWords } from "./cards/Places";
import { countFolders } from "./facts/folders";
import type { Alerts } from "./facts/dismissed";
import { letterOf } from "./facts/disks";
import { type BackupPlace, ms } from "./facts/places";
import { DAY } from "./facts/runs";
import type { Trouble } from "./facts/troubles";

const LINE = "flex items-center gap-x-3 gap-y-1.5 border-t border-bd-soft px-3.5 py-2 text-sm phone:flex-wrap phone:items-start";

/** What ends an alert's line: a way to dismiss it, or to get it back. */
const Ending = createContext<{ is: "open" | "dismissed"; run: () => void } | null>(null);

/** One thing that is wrong, why, and the way to put it right. `raw`: what kopia said, for those who want to know. */
function Line({ tone, icon: Icon, text, more, raw, children }: { tone: "danger" | "warn"; icon: typeof Warning; text: string; more?: string | null | undefined; raw?: string; children?: ReactNode }) {
  const { t } = useTranslation(["overview", "common"]);
  const [showsRaw, setShowsRaw] = useState(false);
  const end = use(Ending);
  const isGone = end?.is === "dismissed";
  const buttons = isGone ? <Button look="quiet" onClick={end.run}>{t("overview:dismissed.back")}</Button>
    : <>{children}{raw && <Button aria-expanded={showsRaw} onClick={() => setShowsRaw(!showsRaw)}>{t(showsRaw ? "overview:trouble.hide" : "overview:trouble.details")}</Button>}</>;
  return (
    <li className={LINE} data-testid={isGone ? "dismissed-alert" : "alert"}>
      <Icon size={17} className={cn("shrink-0 phone:mt-0.5", isGone ? "text-muted" : tone === "danger" ? "text-danger" : "text-warn")} />
      <span className={cn("min-w-0 flex-1", isGone && "text-muted")}><span className="font-medium break-words">{text}</span>{more && <span className="text-xs break-words text-muted"> {more}</span>}
        {raw && <Fold open={showsRaw}><span translate="no" className="block pt-1 font-mono text-(length:--fs-xs) break-words text-muted">{raw}</span></Fold>}</span>
      <span className="flex shrink-0 gap-2 empty:hidden phone:order-last phone:basis-full phone:pl-7">{buttons}</span>
      {end?.is === "open" && <IconButton icon={X} label={t("common:dismiss")} className="phone:-my-1.5" onClick={end.run} />}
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

/** `home`: the repository whose tabs open for what belongs to none. */
function One({ trouble, now, home }: { trouble: Trouble; now: number; home: string | null }) {
  const { t } = useTranslation(["overview", "shell"]);
  switch (trouble.kind) {
    case "gone": {
      const { drive, since, places } = trouble;
      return (
        <Line tone="danger" icon={Plugs} text={t("overview:trouble.gone", { drive: driveName(drive.path), when: format.moment(since) })}
          more={places.length ? t("overview:trouble.goneHolds", { count: places.length, repo: places.map((p) => p.name).join(", ") }) : t("overview:trouble.goneNote")}>
          {home !== null && <Button data-testid="gone-recovery" onClick={() => openTool(home, "recovery", { drive: drive.id })}>{t("overview:trouble.goneOpen")}</Button>}
        </Line>
      );
    }
    case "away": {
      const drive = /^[a-z]:/i.exec(trouble.place.where ?? "")?.[0].toUpperCase();
      return <Line tone="danger" icon={Plugs} text={drive ? t("overview:trouble.away", { repo: trouble.place.name, drive }) : t("overview:trouble.awayElsewhere", { repo: trouble.place.name })} more={t("overview:trouble.awayNote")} raw={trouble.error} />;
    }
    case "behind": {
      const { last, place } = trouble;
      const days = last === null ? 0 : Math.floor((now - last) / DAY);
      return (
        <Line tone="warn" icon={Warning} text={last === null ? t("overview:trouble.behindNever") : t("overview:trouble.behind", { count: days })} more={last === null ? t("overview:trouble.behindNeverNote") : t("overview:trouble.behindSince", { when: format.moment(last / 1000) })}>
          <Button onClick={() => openTab(place.id, "health")}>{t("overview:trouble.show")}</Button>
        </Line>
      );
    }
    case "maintenance": {
      const { place } = trouble;
      const last = ms(trouble.last);
      return (
        <Line tone="warn" icon={Wrench} text={last === null ? t("overview:trouble.noMaintenance", { repo: place.name }) : t("overview:trouble.maintenance", { count: Math.floor((now - last) / DAY), repo: place.name })} more={t("overview:trouble.maintenanceNote")}>
          <Button onClick={() => showMaintenance(place.id)}>{t("overview:trouble.runMaintenance")}</Button>
        </Line>
      );
    }
    case "full": {
      const { place, free, days } = trouble;
      const drive = letterOf(place);
      const size = format.size(free);
      return (
        <Line tone="warn" icon={HardDrives} text={drive ? t("overview:trouble.full", { drive }) : t("overview:trouble.fullElsewhere", { repo: place.name })}
          more={days === null ? t("overview:trouble.fullLeft", { size }) : t("overview:trouble.fullSoon", { size, count: Math.max(1, Math.round(days)) })}>
          <Button onClick={() => openTab(place.id, "repository")}>{t("overview:trouble.show")}</Button>
        </Line>
      );
    }
    case "engine": return <Stopped place={trouble.place} />;
    case "late": {
      const [first] = trouble.rows;
      if (first && trouble.rows.length === 1) return <LateFolder place={trouble.place} row={first} />;
      return <Line tone="warn" icon={Warning} text={t("overview:trouble.lateMany", { count: trouble.rows.length, repo: trouble.place.name })}><Button onClick={() => openTab(trouble.place.id, "sources")}>{t("overview:trouble.show")}</Button></Line>;
    }
    case "job": return <Line tone="danger" icon={XCircle} text={t(trouble.job.state === "failed" ? "overview:trouble.jobFailed" : "overview:trouble.jobErrors", { job: trouble.job.kind_label })} more={trouble.job.label}><Button onClick={() => openJob(trouble.job.job_id)}>{t("overview:trouble.details")}</Button></Line>;
    case "index": return <Line tone="warn" icon={Warning} text={t("overview:trouble.index", { repo: trouble.place.name })} more={trouble.error}><Button onClick={() => showIndexing(trouble.place.id)}>{t("overview:trouble.details")}</Button></Line>;
    case "backblaze": return <Line tone="warn" icon={Warning} text={t("overview:trouble.backblaze")} more={trouble.error}><Button onClick={() => openTab(trouble.place.id, "drives")}>{t("overview:trouble.show")}</Button></Line>;
    case "paused": return (
      <Line tone="warn" icon={Pause} text={t("shell:chip.backupsPaused")} more={trouble.until ? t("overview:trouble.until", { when: format.moment(trouble.until) }) : null}>
        <Button onClick={() => void resumeBackups(null).then(() => notify(t("shell:chip.backupsResumed")), notifyFailure)}>{t("shell:chip.resume")}</Button>
      </Line>
    );
  }
}

const keyOf = (x: Trouble): string => (x.kind === "job" ? x.job.job_id : x.kind === "paused" ? x.kind : `${x.kind}${x.kind === "gone" ? x.drive.id : x.place.id}`);

/** How missing files show beside a headline that says all is well. */
type MissingAs = "today" | "neutral" | "amber" | "line";

/** The page's answer to "is everything fine?", and what to do where it isn't. `tools` stand at its end. */
export function Headline({ places, alerts, now, isRunning, missing, onMissing, home, tools }: {
  places: readonly BackupPlace[]; alerts: Alerts; now: number; /** A backup runs right now. */ isRunning: boolean;
  /** Files that should be in the last backup and aren't. */ missing: number; onMissing: () => void; home: string | null; tools: ReactNode;
}) {
  const { t } = useTranslation("overview");
  const firstWords = useFirstWords();
  const [showsGone, setShowsGone] = useState(false);
  const { open: troubles, dismissed } = alerts;
  const isLoading = alerts.isLoading || places.some((p) => p.isLoading);
  const last = Math.max(0, ...places.map((p) => p.last ?? 0));
  const next = Math.min(Infinity, ...places.map((p) => p.next ?? Infinity));
  const folders = countFolders(places);
  // Nothing is judged before everything is known, so it never says one thing and then another.
  // While the very first ones run, nothing is up to date yet, though a small folder may be done.
  const isStart = isRunning && places.every((p) => p.isNew);
  const first = places.find((p) => p.first)?.first;
  const isSample = places.length > 0 && places.every((p) => p.demo);
  // Without an index nobody knows which folders are late
  const isUnread = places.some((p) => p.isNew && p.last !== null && !p.demo);
  const missingAs = useDesign<MissingAs>("missinghead", "today");
  const good = isUnread ? "unread" : missing > 0 && missingAs === "neutral" ? "ran" : "good";
  const look = isLoading ? "loading" : isSample ? "sample" : troubles.length ? "trouble" : dismissed.length ? "dismissed" : last && !isStart ? good : "first";
  const showsMissing = missing > 0 && !isLoading && look !== "sample" && look !== "first";
  const says = {
    trouble: { icon: Warning, tone: "text-warn", title: t("trouble.title", { count: troubles.length }) },
    loading: { icon: CircleNotch, tone: "text-muted", title: t("looking") },
    // Never "all is well" over something that was only put aside.
    dismissed: { icon: CheckCircle, tone: "text-muted", title: t("dismissed.title") },
    good: { icon: CheckCircle, tone: "text-ok", title: t("good") },
    ran: { icon: CheckCircle, tone: "text-muted", title: t("ran", { count: missing, shown: format.count(missing) }) },
    unread: { icon: Info, tone: "text-muted", title: t("unread") },
    first: { icon: isRunning ? CircleNotch : Info, tone: "text-muted", title: first ? firstWords(first) : t(isRunning ? "firstBackup.runs" : "first") },
    sample: { icon: Info, tone: "text-muted", title: t("sample") },
  }[look];
  const Icon = says.icon;
  const about = [folders > 0 && t("summary", { folders: t("folders", { count: folders }), places: t("places", { count: places.length }) }), last > 0 && t("last", { when: format.ago(last / 1000, now) }), next < Infinity && t("next", { when: format.ago(next / 1000, now) })];
  return (
    <section data-testid="headline" data-look={look} className={cn("rounded-lg border", look === "good" ? "border-ok-bd bg-ok-bg" : "border-bd bg-surface")}>
      <div className="flex flex-wrap items-center gap-3 px-3.5 py-3">
        <Icon size={24} weight={look === "good" ? "fill" : "regular"} className={cn("shrink-0", says.tone, (look === "loading" || (look === "first" && isRunning)) && "animate-spin")} />
        <div className="min-w-48 flex-1" aria-live="polite">
          <h1 className="text-base leading-snug font-semibold">{says.title}</h1>
          <p className="text-xs text-muted">{look === "sample" ? t("sampleNote") : look === "unread" ? t("unreadNote") : look === "first" ? t(isRunning ? "firstRunsNote" : "firstNote") : about.filter(Boolean).join(" · ")}
            {showsMissing && missingAs !== "line" && <>{" · "}<button type="button" data-testid="show-missing" onClick={onMissing} className={cn("tap underline underline-offset-2", missingAs === "amber" ? "inline-flex items-center gap-1 font-semibold text-warn" : "hover:text-fg")}>{missingAs === "amber" && <Warning size={13} />}{look === "ran" ? t("lookThrough") : t("missing", { count: missing })}</button></>}
            {dismissed.length > 0 && !isLoading && <>{" · "}<button type="button" aria-expanded={showsGone} data-testid="show-dismissed" onClick={() => setShowsGone(!showsGone)} className="tap underline underline-offset-2 hover:text-fg">{t("dismissed.count", { count: dismissed.length })}</button></>}
          </p>
        </div>
        <div className="flex gap-2">{tools}</div>
      </div>
      {!isLoading && (
        <ul>
          {troubles.map((x) => <Ending key={keyOf(x)} value={{ is: "open", run: () => alerts.dismiss(x) }}><One trouble={x} now={now} home={home} /></Ending>)}
          {showsMissing && missingAs === "line" && <Line tone="warn" icon={FileDashed} text={t("missingLine", { count: missing, shown: format.count(missing) })}><Button data-testid="show-missing" onClick={onMissing}>{t("lookThroughMore")}</Button></Line>}
          {showsGone && dismissed.map((x) => <Ending key={`gone ${keyOf(x)}`} value={{ is: "dismissed", run: () => alerts.bringBack(x) }}><One trouble={x} now={now} home={home} /></Ending>)}
        </ul>
      )}
    </section>
  );
}
