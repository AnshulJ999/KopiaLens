import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useBackupsLine } from "@/actions/backupsLine";
import { openTab } from "@/address/view";
import { appQuery, repoKind } from "@/data/app";
import { runsHere } from "@/data/backups";
import { engineQuery } from "@/data/engine";
import { useWhyOff } from "@/data/permissions";
import { statsQuery } from "@/data/stats";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { usePolicyName } from "@/panels/exclude/names";
import { showWhoRuns } from "@/panels/repository/WhoRuns";
import { Select } from "@/panels/settings/controls";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { notify, notifyFailure } from "@/ui/notice";
import { Callout, Note } from "@/ui/parts";
import { backUp, leave, NotSaved, savePolicies, withKnown } from "../finish";
import type { Plan } from "../usePlan";
import { useFollowed, useSoon } from "./When";

/** More than this takes a while the first time, on any computer. */
const LONG = 50_000_000_000;

/** What the choices add up to, where it goes, and the two ways to finish. */
export function Summary({ plan }: { plan: Plan }) {
  const { t } = useTranslation(["newbackup", "backups", "common", "files"]);
  const { repo, choices, folders, figures, isFirst, when, keep, next, startsAtOnce, writes, reach, isReady } = plan;
  const { size, left, out, files, isSized, isMeasuring } = figures;
  const policyName = usePolicyName(repo);
  const followed = useFollowed(plan);
  const soon = useSoon();
  const line = useBackupsLine(repo);
  const off = useWhyOff(repo, "non_destructive");
  const { data: repos = [] } = useTabQuery({ ...appQuery, select: (s) => s.repos.filter((r) => repoKind(r) === "kopia" && (!r.demo || r.id === repo)) });
  // A description can only be given to a backup that KopiaLens starts itself.
  const { data: byServer = false } = useTabQuery({ ...engineQuery, select: (s) => runsHere(s.repos.find((r) => r.repo === repo)) && !choices.description });
  const { data: free } = useTabQuery({ ...statsQuery(repo), select: (s) => s.parsed?.available ?? null });
  const [busy, setBusy] = useState<"saving" | "starting" | null>(null);
  const [problem, setProblem] = useState("");
  const here = repos.find((r) => r.id === repo);
  // What is backed up here already only adds what changed since, however big it is.
  const isKnown = folders.length > 0 && folders.every((f) => f.snapshots > 0);
  const isTight = !isKnown && left !== null && free !== null && free !== undefined && left > free;
  const disk = here?.storage?.config?.path?.slice(0, 2).toLowerCase() ?? "";
  const onOneDrive = /^[a-z]:$/.test(disk) && folders.some((f) => f.path.slice(0, 2).toLowerCase() === disk);
  const others = reach.sources.length;
  const elsewhere = reach.bytes;
  const toSave = withKnown(writes, folders);

  const finish = async (how: "now" | "save") => {
    const facts = [
      [t("newbackup:ask.folders"), folders.map((f) => f.path).join(", ")] as const,
      ...writes.filter((w) => w.add.length).map((w) => [t("newbackup:ask.rules", { policy: policyName(w.target) }), w.add.join(", ")] as const),
      ...(reach.isLooking || reach.isUnknown ? [[t("newbackup:ask.also"), t("newbackup:ask.alsoUnknown")] as const]
        : others ? [[t("newbackup:ask.also"), elsewhere > 0 ? t("newbackup:ask.alsoSize", { count: others, size: format.size(elsewhere) }) : t("newbackup:ask.alsoNone", { count: others })] as const] : []),
    ];
    const isPlanned = how === "save" && next !== null;
    // Starting at once needs no question, unless it changes backups that aren't on this page.
    if ((how === "save" || others > 0 || reach.isLooking || reach.isUnknown) && !await ask({
      title: how === "now" ? t("newbackup:ask.now", { count: folders.length }) : startsAtOnce ? t("newbackup:ask.atOnce") : isPlanned ? t(isKnown ? "newbackup:ask.plannedNext" : "newbackup:ask.planned", { when: soon(next) }) : t("newbackup:ask.unplanned"),
      ...(how === "save" && !isKnown && { body: startsAtOnce && next ? t("newbackup:ask.atOnceAbout", { when: soon(next) }) : isPlanned ? t(left === null ? "newbackup:ask.plannedAbout" : "newbackup:ask.plannedSize", { size: format.size(left ?? 0) }) : t("newbackup:ask.unplannedAbout") }),
      facts, confirm: t(how === "now" ? "newbackup:now" : "newbackup:ask.save"),
    })) return;
    setProblem("");
    try {
      const all = how === "now" && !byServer ? writes : toSave;
      if (all.length) {
        setBusy("saving");
        await savePolicies(repo, all, folders.map((f) => f.path).join(", "));
      }
      if (how === "now") {
        setBusy("starting");
        const started = await backUp(repo, folders, choices.description, byServer);
        if (!started) return;
        if (folders.length > 1) notify(t("newbackup:started", { count: started, repo: here?.name ?? repo }));
      } else notify(startsAtOnce ? t("newbackup:savedAtOnce") : isPlanned && !isKnown ? t("newbackup:savedPlanned", { when: soon(next) }) : t(isPlanned ? "newbackup:savedKnown" : "newbackup:saved"));
      leave(repo);
    } catch (error) {
      if (error instanceof NotSaved) setProblem(t("newbackup:notSaved", { policy: policyName(error.target), reason: error.message }));
      else notifyFailure(error as Error);
    } finally {
      setBusy(null);
    }
  };

  const keptFor = keep === "follow" ? followed.keeps : t(`newbackup:keep.${keep}.short`);
  const runs = when === "follow" ? followed.schedule : when === "day" || when === "week" ? t(`newbackup:runs.${when}`, { time: choices.time }) : t(`newbackup:runs.${when}`);
  const rows = [
    [t("newbackup:sum.to"), repos.length > 1
      ? <Select key="to" value={repo} aria-label={t("newbackup:sum.to")} data-testid="backup-to" onChange={(e) => openTab(e.target.value, "new-backup")} className="h-7 w-full text-xs">{repos.map((r) => <option key={r.id} value={r.id}>{r.name}</option>)}</Select>
      : <span key="to" translate="no">{here?.name}</span>],
    [t("newbackup:sum.runs"), runs],
    [t("newbackup:sum.kept"), keptFor],
    isKnown ? [t("newbackup:sum.nextOne"), t("newbackup:sum.nextCopies")] : [t("newbackup:sum.first"), t(left !== null && left > LONG ? "newbackup:sum.firstLong" : "newbackup:sum.firstCopies")],
    ...(!isKnown && left !== null && free ? [[t("newbackup:sum.space"), t("newbackup:sum.spaceOf", { need: format.size(left), free: format.size(free) })] as const] : []),
  ] as const;
  const isOff = !isReady || busy !== null || off !== null;
  return (
    <section data-testid="backup-summary" className="space-y-3 rounded-lg border border-bd bg-surface p-3.5" aria-label={t("newbackup:sum.label")}>
      <div className={cn(isMeasuring && "kl-waiting")}>
        <p className="text-xs text-muted">{t("newbackup:sum.toBackUp")}</p>
        <p data-testid="to-back-up" className="text-2xl leading-tight font-semibold tabular-nums">{left === null ? "—" : format.size(left)}</p>
        {files !== null && !out && <p className="text-xs text-muted tabular-nums">{t("files:count", { count: files, shown: format.count(files) })}</p>}
        {size !== null && isSized && (
          <>
            <div aria-hidden className="mt-2 h-1.5 overflow-hidden rounded-full bg-bd"><div className="h-full rounded-full bg-ok-solid transition-[width] duration-300" style={{ width: `${size ? Math.max(1, (left ?? 0) / size * 100) : 0}%` }} /></div>
            <p className="mt-1 flex justify-between gap-2 text-xs text-muted tabular-nums"><span>{t("newbackup:sum.onDisk", { size: format.size(size) })}</span>{out > 0 && <span data-testid="left-out" className="text-ok">{t("newbackup:sum.leftOut", { size: format.size(out) })}</span>}</p>
          </>
        )}
      </div>
      <dl className="space-y-1.5 text-xs">{rows.map(([name, value]) => <div key={name} className="flex items-baseline gap-3"><dt className="w-20 shrink-0 text-muted">{name}</dt><dd className="min-w-0 flex-1 break-words">{value}</dd></div>)}</dl>
      {isTight && <Callout>{t("newbackup:sum.tight")}</Callout>}
      {onOneDrive && <Callout>{t("newbackup:sum.oneDrive", { drive: disk.toUpperCase() })}</Callout>}
      {(others > 0 || reach.isLooking || reach.isUnknown) && isReady && <Note data-testid="reach">{reach.isUnknown ? t("newbackup:sum.reachUnknown") : others > 0 && t(elsewhere > 0 ? "newbackup:sum.reachSize" : "newbackup:sum.reach", { count: others, size: format.size(elsewhere) })}{reach.isLooking && ` ${t("newbackup:sum.reachLooking")}`}</Note>}
      {problem && <Callout danger role="alert">{problem}</Callout>}
      {off && <Note className="text-warn">{off}</Note>}
      <div className="grid gap-2">
        <Button look="primary" className="h-9" data-testid="back-up-now" disabled={isOff} onClick={() => void finish("now")}>{t(busy === "saving" ? "newbackup:saving" : busy === "starting" ? "newbackup:starting" : "newbackup:now")}</Button>
        <Button className="h-9" data-testid="save-backup" disabled={isOff || !toSave.length} title={isReady && !toSave.length ? t("newbackup:nothingToSave") : undefined} onClick={() => void finish("save")}>
          {isKnown ? t("newbackup:saveChanges") : startsAtOnce ? t("newbackup:saveOnly") : next === null ? t("newbackup:save") : t("newbackup:savePlanned", { when: soon(next) })}
        </Button>
      </div>
      {line && <Note title={line.tip} className={cn(line.tone === "warn" && "text-warn", line.tone === "danger" && "text-danger")}>{line.text}. <button type="button" className="tap underline underline-offset-2 hover:text-fg" onClick={() => showWhoRuns(repo)}>{t("backups:whoRuns")}</button></Note>}
      {isFirst && <Note>{t("newbackup:sum.later")}</Note>}
    </section>
  );
}
