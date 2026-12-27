import { ArrowsIn, ArrowsOut } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { openTab } from "@/address/view";
import { api } from "@/api/client";
import { hostQuery } from "@/data/host";
import { type FollowedJob, jobQuery, type JobResult, percentOf } from "@/data/jobs";
import { useRepoLabel } from "@/data/repoNames";
import * as format from "@/format/format";
import { showMaintenance } from "@/panels/maintenance/Maintenance";
import { FieldChanges } from "@/panels/policy/FieldRows";
import { RuleDiff } from "@/panels/policy/RuleDiff";
import { recall, remember } from "@/state/browser";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { copyText } from "@/ui/copy";
import { Button, IconButton } from "@/ui/Button";
import { LogView } from "@/ui/LogView";
import { notifyFailure } from "@/ui/notice";
import { closePanels } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { SafePanel } from "@/ui/panel/SafePanel";
import { Bar, Callout, Note, Segments } from "@/ui/parts";
import { ViewError } from "@/ui/ViewError";
import { Counters } from "./Counters";
import { NotRestored } from "./NotRestored";
import { StorageSilent } from "./StorageSilent";
import { closeJob, forgetHeld, startJob, useHeldDeletes, useOpenJob } from "./job";
import { placeText } from "./waiting";

const DELETES = ["remove_files", "prune_versions", "snapshot_delete"];

const LINES_DRAWN = 400;
const PER_FILE = /^(\d\d:\d\d:\d\d )?will remove file /i;

const deletes = (j: FollowedJob) => DELETES.includes(j.kind) || !!j.also_deletes;



function useWords(job: FollowedJob) {
  const { t } = useTranslation("jobs");
  const { state, errors, total, done, kind, dry, not_restored: missing } = job;
  const failed = errors && !missing ? [t("failedCount", { count: errors })] : [];
  const progress = () => {
    if (job.in_line) return [job.progress_text, placeText(job.in_line)].filter(Boolean).join(" · ");
    if (total > 1) return [t(kind === "policy_write" ? "steps" : "batches", { done, count: total }), `${percentOf(job)}%`, ...failed].join(" · ");
    return state === "running" ? job.progress_text || t("working") : "";
  };
  const outcome = () => {
    if (state === "running") return dry ? t("dryRunning") : "";
    if (state === "failed") return t("failed");
    if (state === "interrupted") return t("interrupted");
    if (job.removed_nothing) return t("nothingRemoved");
    if (state === "done" && missing) return t("finishedWithout", { count: missing.count, shown: format.count(missing.count) });
    const { already_gone: gone = 0, kept_existing: kept = 0 } = job;
    if (state === "done" && kept) return t("finishedKept", { count: kept, shown: format.count(kept) });
    if (state === "done" && gone) return [t("finishedGone", { count: gone, shown: format.count(gone) }), ...failed].join(" · ");
    return [t(state === "stopped" ? "stopped" : "finished"), ...failed].join(" · ");
  };

  // kopia's last line, said plainly.
  const verified = () => {
    if (kind !== "snapshot_verify" || state !== "done") return "";
    const found = job.lines.findLast((line) => line.includes("Finished processing"))
      ?.match(/Finished processing ([\d,]+) objects \(([^)]*)\)\. Read ([\d,]+) files \(([^)]*)\)/);
    return found ? t("verified", { objects: found[1] ?? "", size: found[2] ?? "", files: found[3] ?? "", read: found[4] ?? "" }) : "";
  };
  return { progress: progress(), outcome: outcome(), verified: verified() };
}

/** What a policy was and is now. */
function Written({ repo, name, result: { ok, matches, error, before = [], after = [], stored = after, fields = [] } }: { repo: string; name: string; result: JobResult }) {
  const { t } = useTranslation("jobs");
  if (!ok) return <Callout>{name}: {error || t("notAdded")}</Callout>;
  return (
    <div className="space-y-1">
      <p className={cn("text-xs font-medium break-words", matches ? "text-ok" : "text-warn")}>{matches ? t("saved", { target: name }) : t("storedOther")}</p>
      {fields.length > 0 && <FieldChanges repo={repo} changes={fields} />}
      {JSON.stringify(before) !== JSON.stringify(stored) && <RuleDiff label={name} before={before} after={stored} />}
    </div>
  );
}

function Results({ job }: { job: FollowedJob }) {
  const { t } = useTranslation("jobs");
  const waiting = useHeldDeletes((s) => s.held[job.job_id]);
  if (!job.results?.length && !job.held) return null;
  const runAnyway = async () => {
    if (!waiting) return;
    const added = job.results?.filter((r) => r.ok).length ?? 0;
    const yes = await ask({
      title: t("anyway.title"), facts: [[t("anyway.rules"), t("anyway.added", { added, count: job.results?.length ?? 0 })]], callout: t("anyway.callout"), confirm: t("anyway.confirm"), danger: true,
    });
    if (yes && await startJob(waiting.kind, job.repo, waiting.params, job.label)) forgetHeld(job.job_id);
  };
  const name = (target: string) => (target === "global" ? t("global") : target.slice(target.indexOf(":") + 1));
  return (
    <div className="max-h-[40vh] shrink-0 space-y-2 overflow-auto border-b border-bd px-4 py-3">
      {job.held && <Callout className="flex flex-wrap items-center gap-3"><span className="flex-1">{t("held")}</span>{waiting && <Button look="danger" className="h-6" onClick={() => void runAnyway()}>{t("anyway.button")}</Button>}</Callout>}
      {job.results?.map((result) => <Written key={result.target} repo={job.repo} name={name(result.target)} result={result} />)}
    </div>
  );
}

function Output({ job }: { job: FollowedJob }) {
  const { t } = useTranslation("jobs");
  const [mode, setMode] = useState(() => recall("kl-jobmode", "clean"));
  const [tall, setTall] = useState(false);
  const kept = mode === "clean" ? job.lines.filter((line) => !PER_FILE.test(line)) : job.lines;
  const hidden = job.lines.length - kept.length;
  const earlier = Math.max(0, kept.length - LINES_DRAWN) + job.early;
  const counts = [t("lines", { count: job.line_count }), ...(hidden ? [t("filtered", { count: hidden })] : []), ...(earlier ? [t("earlier", { count: earlier })] : [])];
  return (
    <section className="px-4 py-3">
      <div className="mb-1.5 flex items-center gap-2 text-xs">
        <h3 className="font-semibold">{t("output")}</h3><span className="flex-1 truncate text-muted">{counts.join(" · ")}</span>
        <Segments value={mode} label={t("output")} choices={[{ id: "clean", label: t("clean") }, { id: "raw", label: t("raw") }]}
          onChoose={(next) => { setMode(next); remember("kl-jobmode", next); }} />
        <IconButton icon={tall ? ArrowsIn : ArrowsOut} label={tall ? t("collapse") : t("expand")} className="-mr-1.5 phone:hidden" onClick={() => setTall(!tall)} />
      </div>
      <LogView lines={kept.slice(-LINES_DRAWN)} empty={t("waiting")} className={cn("transition-[height] duration-200 ease-out", tall ? "h-[55vh]" : "h-44 phone:h-[55dvh]")} />
    </section>
  );
}

const ASKED_BEFORE_STOP = ["maintenance", "restore"] as const;

function Tools({ job, repoName }: { job: FollowedJob; repoName: string }) {
  const { t } = useTranslation("jobs");
  const close = useClosePanel();
  const showTask = () => { closeJob(); closePanels(); openTab(job.repo, "tasks", { task: `job:${job.job_id}` }); };
  const details = !job.dry && <Button look="quiet" title={t("detailsTip")} data-testid="job-details" onClick={showTask}>{t("details")}</Button>;
  if (job.state !== "running") return details;
  const stop = async () => {
    // One that waits hasn't changed anything yet
    const kind = job.in_line ? undefined : ASKED_BEFORE_STOP.find((k) => k === job.kind);
    if (kind) {
      const yes = await ask({
        title: t(`stop.${kind}.title`), callout: t(job.replaces_files ? "stop.restore.replacing" : `stop.${kind}.callout`), confirm: t(`stop.${kind}.confirm`), danger: true,
        facts: [[t("repo"), repoName], ...(kind === "restore" && job.target ? [[t("restoringTo"), job.target] as const] : []), [t("running"), format.elapsed(job.elapsed)]],
      });
      if (!yes) return;
    }
    await api.post("/api/jobs/stop", { job_id: job.job_id }).catch(notifyFailure);
  };
  return (
    <>
      {details}
      <Button look="danger" data-testid="job-stop" onClick={() => void stop()}>{t("stopButton")}</Button>
      <Button look="quiet" onClick={close}>{t("background")}</Button>
    </>
  );
}

const JobTitle = ({ job }: { job: FollowedJob }) => {
  const { t } = useTranslation("jobs");
  return <><span className="truncate">{job.kind_label}</span>{job.dry && <span className="kl-pill">{t("dryRun")}</span>}{job.in_line ? <span className="kl-pill">{t("queue.pill")}</span> : job.state === "running" && <span className="size-2 shrink-0 animate-pulse rounded-full bg-warn" />}</>;
};
/** What is worth knowing about this kind of job. */
function useAbout(job: FollowedJob | undefined): string {
  const { t } = useTranslation("jobs");
  if (!job) return "";
  if (deletes(job)) return job.state === "failed" || (!job.dry && (job.state === "interrupted" || (job.state === "done" && !job.held))) ? "" : t("about.delete");
  if (job.kind === "maintenance") return t("about.maintenance");
  if (job.kind === "restore") return job.target ? t("about.restore", { folder: job.target }) : "";
  return job.kind === "policy_write" ? t("about.policy") : "";
}

const Incomplete = ({ files }: { files: string[] }) => {
  const { t } = useTranslation("jobs");
  return (
    <Callout data-testid="job-incomplete">
      <p>{t("incomplete", { count: files.length, shown: format.count(files.length) })}</p>
      <ul className="mt-1 font-mono text-xs break-all">{files.map((path) => <li key={path} translate="no">{path}</li>)}</ul>
    </Callout>
  );
};

function Body({ job }: { job: FollowedJob }) {
  const { t } = useTranslation(["jobs", "repository"]);
  const words = useWords(job);
  const running = job.state === "running";
  const partly = job.state === "done" && (!!job.not_restored || !!job.removed_nothing);
  const bad = !partly && (job.state === "failed" || job.errors > 0);
  return (
    <>
      <div className="flex flex-col gap-1.5 border-b border-bd px-4 py-3">
        <Bar value={job.in_line ? 0 : percentOf(job)} label={job.kind_label} />
        <div className="flex items-center gap-2 text-xs text-muted">
          <span className="min-w-0 flex-1 truncate">{words.progress}</span>
          <span data-field="outcome" className={cn(bad ? "text-danger" : partly || running || job.state === "stopped" || job.state === "interrupted" ? "text-warn" : "text-ok")}>{words.outcome}</span>
          <span className="tabular-nums">{t("jobs:elapsed", { time: format.elapsed(job.elapsed) })}</span>
        </div>
        {job.storage_silent_since && <StorageSilent since={job.storage_silent_since} />}
        {job.state === "failed" && job.error && <p className="text-xs break-words text-danger">{job.error}</p>}
        {job.freed && <p className="text-xs font-medium text-ok">{t("jobs:freed", { size: format.size(job.freed.freed), now: format.size(job.freed.after) })}</p>}
        {words.verified && <p className="text-xs font-medium text-ok">{words.verified}</p>}
        {!!job.removed_unfinished && <Note>{t("jobs:removedUnfinished", { count: job.removed_unfinished, shown: format.count(job.removed_unfinished) })}</Note>}
        {!!job.maybe_incomplete?.length && <Incomplete files={job.maybe_incomplete} />}
        {!!job.kept_last && <Note>{t("jobs:keptLast", { count: job.kept_last, shown: format.count(job.kept_last) })}</Note>}
        {job.removed_nothing && !job.kept_last && <Note>{t("jobs:nothingRemovedWhy")}</Note>}
        {deletes(job) && !job.dry && job.state === "interrupted" && <Note>{t("jobs:interruptedDelete")}</Note>}
        {deletes(job) && !job.dry && job.state === "done" && !job.held && !job.removed_nothing && (
          <div className="flex items-center gap-2"><Note>{t("jobs:spaceLater")}</Note><Button look="quiet" className="h-5.5" data-testid="job-maintenance" onClick={() => showMaintenance(job.repo)}>{t("repository:maintenance.run")}</Button></div>
        )}
      </div>
      <Counters of={job.counters} className="border-b border-bd" />
      {job.not_restored && <NotRestored of={job.not_restored} />}
      <Results job={job} />
      <Output job={job} />
    </>
  );
}

function JobPanel({ id }: { id: string }) {
  const { t } = useTranslation(["jobs", "common"]);
  const { data: job, error, refetch } = useQuery(jobQuery(id));
  const { data: host } = useQuery(hostQuery);
  const label = useRepoLabel();
  const about = useAbout(job);
  const command = job?.commands_text;
  const restored = host?.can_open && job?.kind === "restore" && job.state === "done" ? job.target : undefined;
  // One frame from the first moment on, so closing it while the job is still on its way holds.
  return (
    <Panel
      id="job"
      size="large"
      title={job ? <JobTitle job={job} /> : t("jobs:job")}
      onClose={closeJob}
      {...(job && {
        help: t("jobs:help"), docs: "job-panel",
        subtitle: <span translate="no" className="font-mono">{[label(job.repo), job.label, t("jobs:jobId", { id: job.job_id.slice(0, 6) })].filter(Boolean).join(" · ")}</span>,
        tools: <Tools job={job} repoName={label(job.repo)} />, closeButton: job.state !== "running",
      })}
      {...((about || command || restored) && {
        footer: {
          start: <Note>{about}</Note>,
          end: (
            <>
              {restored && <Button onClick={() => void api.post("/api/restore/open", { path: restored }).catch(notifyFailure)}>{t("jobs:openFolder")}</Button>}
              {command && <Button look="quiet" onClick={() => copyText(command)}>{t("common:copyCommand")}</Button>}
            </>
          ),
        },
      })}
    >
      {job ? <Body job={job} /> : error ? <div className="pb-16"><ViewError title={t("jobs:cantOpen")} error={error} onRetry={() => void refetch()} /></div> : <div className="h-64" />}
    </Panel>
  );
}

export function JobPanelHost() {
  const id = useOpenJob((s) => s.id);
  return id && <SafePanel key={id} onClose={closeJob}><JobPanel id={id} /></SafePanel>;
}
