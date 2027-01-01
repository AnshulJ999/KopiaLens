import { ArrowsOut, SquareHalfBottom, X } from "@phosphor-icons/react";
import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { appQuery } from "@/data/app";
import { useRepoLabel } from "@/data/repoNames";
import { progressOf, secondsOf, stopTask, type TaskLog, taskQuery } from "@/data/tasks";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { useIsPhone } from "@/look/layout";
import { useNow } from "@/look/now";
import { Counters } from "@/panels/job/Counters";
import { openJob } from "@/panels/job/job";
import { StorageSilent } from "@/panels/job/StorageSilent";
import { savePrefs, usePref } from "@/state/prefs";
import { Button, IconButton } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { Loading } from "@/ui/Loading";
import { LogView } from "@/ui/LogView";
import { notify, notifyFailure } from "@/ui/notice";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Bar, Segments } from "@/ui/parts";
import { ViewError } from "@/ui/ViewError";
import { removedOf, summaryOf, toneOf, whatOf } from "./words";

const COLOUR = { neutral: "text-muted", ok: "text-ok", warn: "text-warn", danger: "text-danger", accent: "text-accent" } as const;
const TELLING = /file|byte|size|error/i;
const TOLD = 3;

/** An open task, whichever way it is shown. */
function useTask(id: string) {
  const { t } = useTranslation("tasks");
  const [log, setLog] = useState<TaskLog>("own");
  const { data: task, error, refetch } = useTabQuery(taskQuery(id, log));
  // The other log is read from its start, and meanwhile the task itself is known already.
  const { data: own } = useTabQuery({ ...taskQuery(id, "own"), enabled: false });
  const label = useRepoLabel();
  const now = useNow(1000);
  const shown = task ?? own;
  const { data: repoName = "" } = useTabQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === shown?.repo)?.name });
  const stop = async () => {
    if (!shown) return;
    const yes = await ask({
      title: t("stop.ask", { kind: shown.kind.toLowerCase() || t("stop.task") }), facts: [[t("columns.what"), whatOf(shown)], [t("columns.repository"), repoName]], confirm: t("stop.confirm"), danger: true,
    });
    if (yes) await stopTask(id).then(() => notify(t("stop.stopping")), notifyFailure);
  };
  return { shown, lines: task?.lines ?? [], cut: !!task?.cut, log, setLog, error, refetch, now, where: shown ? `${label(shown.repo)} · ${whatOf(shown)}` : "", repoName, stop };
}
type OpenedTask = ReturnType<typeof useTask>;

const Fact = ({ name, value, className }: { name: string; value: ReactNode; className?: string | undefined }) => <span><span className="text-muted">{name}</span> <span className={className}>{value}</span></span>;

function Body({ side, of: { shown: task, lines, cut, log, setLog, error, refetch, now, repoName } }: { of: OpenedTask; /** The room at the sides, as wide as the header's. */ side: "px-3" | "px-4" }) {
  const { t } = useTranslation("tasks");
  if (!task) return error ? <div className="pb-10"><ViewError title={t("cantOpen")} error={error} onRetry={() => void refetch()} /></div> : <Loading />;
  const { percent } = progressOf(task, now);
  const took = secondsOf(task, now);
  const told = Object.entries(task.counters).filter(([name, c]) => c.value && TELLING.test(name)).toSorted(([, a], [, b]) => Number(b.level === "error") - Number(a.level === "error")).slice(0, TOLD);
  const boxes: { name: string; value: string; className?: string | undefined }[] = [
    { name: t("columns.repository"), value: repoName }, { name: t("columns.what"), value: whatOf(task) },
    ...told.map(([name, c]) => ({ name, value: c.units === "bytes" ? format.size(c.value ?? 0) : format.count(c.value ?? 0), className: c.level === "error" ? "text-danger" : c.level === "warning" ? "text-warn" : undefined })),
  ];
  const hasCounters = Object.values(task.counters).length > 0;
  return (
    <div className="flex h-full min-h-0 flex-col phone:h-auto">
      <div className={cn("flex shrink-0 flex-wrap gap-x-6 gap-y-1 border-b border-bd py-2 text-xs tabular-nums", side)} data-testid="task-times">
        <span className={cn("font-medium break-words", COLOUR[toneOf(task)])}>{summaryOf(task, now)}</span>
        {task.start !== null && !task.in_line && <Fact name={t("facts.started")} value={format.time(task.start, true).shown} />}
        {task.end !== null && <Fact name={t("facts.finished")} value={format.time(task.end, true).shown} />}
        {took !== null && <Fact name={t("facts.duration")} value={format.duration(took)} />}
        {!!task.total && <Fact name={t("facts.steps")} value={t("facts.of", { done: task.done ?? 0, total: task.total })} />}
      </div>
      {task.storage_silent_since && <div className={cn("shrink-0 border-b border-bd py-2", side)}><StorageSilent since={task.storage_silent_since} /></div>}
      {task.removed && <p className={cn("shrink-0 border-b border-bd py-2 text-xs", side)} data-testid="task-removed">{removedOf(task.removed)}</p>}
      {percent !== null && <div className={cn("shrink-0 border-b border-bd py-2", side)}><Bar value={percent} label={t("status.running")} /></div>}
      <dl className={cn("grid shrink-0 grid-cols-2 gap-2 border-b border-bd py-2 @lg:grid-cols-5", side)} data-testid="task-summary">
        {boxes.map(({ name, value, className }) => <div key={name} className="min-w-0 rounded border border-bd-soft px-2 py-1"><dt className="text-[0.625rem] text-muted">{name}</dt><dd title={value} className={cn("truncate text-xs font-medium", className)}>{value}</dd></div>)}
      </dl>
      <div className="flex min-h-0 flex-1 @max-[40rem]:flex-col">
        {hasCounters && <div className="w-64 shrink-0 overflow-auto border-r border-bd-soft @max-[40rem]:max-h-48 @max-[40rem]:w-full @max-[40rem]:border-r-0 @max-[40rem]:border-b"><Counters of={task.counters} /></div>}
        <div className="flex min-h-0 min-w-0 flex-1 flex-col">
          {task.kopia_log && (
            <div className="flex shrink-0 items-center gap-2 border-b border-bd-soft px-2 py-1 text-xs">
              <Segments label={t("log.label")} data-testid="task-log" value={log} onChoose={setLog} choices={[{ id: "own", label: t("log.own") }, { id: "kopia", label: t("log.kopia") }]} />
              {log === "kopia" && <span className="text-muted">{t(cut ? "log.cut" : "log.whole")}</span>}
            </div>
          )}
          <LogView lines={lines} details empty={t(task.status === "running" ? "log.waiting" : "log.none")} className="min-h-32 flex-1 rounded-none border-0 phone:h-[50dvh]" />
        </div>
      </div>
    </div>
  );
}

const Title = ({ of: { shown } }: { of: OpenedTask }) => <>{shown?.kind}{shown?.status === "running" && !shown.in_line && <span className="size-2 shrink-0 animate-pulse rounded-full bg-warn" />}</>;

/** Stop, the way to the job panel, and the other way of showing it. */
function Tools({ of: { shown: task, stop }, docked, onLeave }: { of: OpenedTask; docked: boolean; onLeave: () => void }) {
  const { t } = useTranslation("tasks");
  const phone = useIsPhone();
  if (!task) return null;
  const { job_id: job, status } = task;
  return (
    <>
      {status === "running" && <Button look="danger" data-testid="task-stop" onClick={() => void stop()}>{t("stop.button")}</Button>}
      {job && <Button look="quiet" onClick={() => { onLeave(); openJob(job); }}>{t("openJob")}</Button>}
      {!phone && <IconButton icon={docked ? ArrowsOut : SquareHalfBottom} data-testid="task-view-switch" label={t(docked ? "asWindow" : "asPanel")} onClick={() => void savePrefs({ task_view: docked ? "popup" : "panel" }).catch(notifyFailure)} />}
    </>
  );
}

function PanelTools({ of }: { of: OpenedTask }) {
  return <Tools of={of} docked={false} onLeave={useClosePanel()} />;
}

/** One task with its figures and output: over the list, or as a strip under it. The choice is remembered. */
export function OpenTask({ id, onClose }: { id: string; onClose: () => void }) {
  const { t } = useTranslation(["tasks", "common"]);
  const task = useTask(id);
  const phone = useIsPhone();
  const docked = usePref("task_view") === "panel" && !phone;
  if (!docked) {
    return (
      <Panel id="task" size="wide" tall title={<Title of={task} />} subtitle={task.where} tools={<PanelTools of={task} />} onClose={onClose}>
        <div className="@container h-full"><Body of={task} side="px-4" /></div>
      </Panel>
    );
  }
  return (
    <section aria-label={task.shown?.kind} data-testid="panel-task" className="@container flex h-88 shrink-0 flex-col overflow-hidden rounded-lg border border-bd bg-surface">
      <header className="flex shrink-0 items-center gap-2 border-b border-bd px-3 py-1.5">
        <div className="min-w-0 flex-1"><h2 className="flex items-center gap-2 text-sm font-medium"><Title of={task} /></h2><p title={task.where} className="truncate text-xs text-muted">{task.where}</p></div>
        <Tools of={task} docked onLeave={onClose} /><IconButton icon={X} label={t("common:close")} data-testid="close-panel" onClick={onClose} />
      </header>
      <div className="min-h-0 flex-1"><Body of={task} side="px-3" /></div>
    </section>
  );
}
