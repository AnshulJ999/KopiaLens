import { ArrowClockwise } from "@phosphor-icons/react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useView } from "@/address/view";
import { appQuery } from "@/data/app";
import { mountsQuery } from "@/data/mounts";
import { usePermissions } from "@/data/permissions";
import { useRepoLabel } from "@/data/repoNames";
import { figuresOf, progressOf, secondsOf, type Task, tasksQuery } from "@/data/tasks";
import { useIsPhone } from "@/look/layout";
import { useNow } from "@/look/now";
import { MountList } from "@/panels/mounts/MountList";
import { useRefresh } from "@/data/refresh";
import { useTabQuery } from "@/data/tabQuery";
import { savePrefs, usePref } from "@/state/prefs";
import { say } from "@/text/text";
import { Help } from "@/ui/Help";
import { Loading } from "@/ui/Loading";
import { notifyFailure } from "@/ui/notice";
import { NOTHING, type TableSpec } from "@/ui/table/columns";
import { tableEntries } from "@/ui/table/menu";
import { Table } from "@/ui/table/Table";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import { ViewError } from "@/ui/ViewError";
import { OpenTask } from "./OpenTask";
import { statusText, toneOf, whatOf } from "./words";

/** What the tab's address can say. `of`: the repository whose tasks show; `task`: the open one. */
export const TASKS = { status: "all", kind: "", of: "", q: "", task: "" };
const STATUSES = ["all", "running", "failed"] as const;
const AGAIN = 5000;

interface Row extends Task, ReturnType<typeof figuresOf> {
  open: () => void;
  what: string;
  repoName: string;
  seconds: number | null;
  percent: number | null;
}

const orNothing = (value: number) => value || NOTHING;

const tasksTable: TableSpec<Row> = {
  id: "tasks", rowId: (r) => r.id, sort: { column: "start", descending: true }, select: "one", empty: "tasks:none", actions: [],
  open: (r) => r.open(),
  columns: [
    { id: "start", title: "tasks:columns.started", card: "note", cell: { kind: "time", value: (r) => r.start } },
    { id: "status", title: "tasks:columns.status", card: "value", min: 7, sort: { by: "value", key: (r) => r.status },
      cell: { kind: "text", strong: true, tone: toneOf, value: (r) => (r.percent === null ? statusText(r) : say({ key: "tasks:runningAt", values: { percent: r.percent } })) } },
    { id: "kind", title: "tasks:columns.kind", card: "note", min: 6, cell: { kind: "text", value: (r) => r.kind } },
    { id: "what", title: "tasks:columns.what", card: "title", grows: true, min: 14, max: 200, cell: { kind: "text", value: (r) => r.what, tip: (r) => r.error || r.description } },
    { id: "repo", title: "tasks:columns.repository", card: "note", cell: { kind: "text", value: (r) => r.repoName } },
    { id: "took", title: "tasks:columns.took", card: "note", cell: { kind: "duration", value: (r) => r.seconds ?? NOTHING } },
    { id: "files", title: "tasks:columns.files", tip: "tasks:tips.files", cell: { kind: "count", value: (r) => orNothing(r.files) } },
    { id: "hashed", title: "tasks:columns.hashed", tip: "tasks:tips.hashed", min: 5, cell: { kind: "size", value: (r) => orNothing(r.hashed) } },
    { id: "cached", title: "tasks:columns.cached", tip: "tasks:tips.cached", min: 5, cell: { kind: "size", value: (r) => orNothing(r.cached) } },
    { id: "uploaded", title: "tasks:columns.uploaded", tip: "tasks:tips.uploaded", min: 5, cell: { kind: "size", value: (r) => orNothing(r.uploaded) } },
    { id: "errors", title: "tasks:columns.errors", cell: { kind: "count", value: (r) => orNothing(r.errors), tone: () => "danger" } },
  ],
};

type View = typeof TASKS;

/** The tab. What it shows is kept in the address. */
export function Tasks({ repo }: { repo: string }) {
  const [view, change] = useView(repo, "tasks", TASKS);
  return <TaskList repo={repo} view={view} change={change} />;
}

/** Backups, maintenance and KopiaLens's own jobs, of every repository. `named`: its window says already what it is. */
export function TaskList({ repo, view, change, named }: { repo: string; view: View; change: (part: Partial<View>) => void; named?: boolean }) {
  const { t } = useTranslation(["tasks", "shell"]);
  const phone = useIsPhone();
  const may = usePermissions(repo);
  const label = useRepoLabel();

  const now = useNow(AGAIN);
  const hideRoutine = usePref("task_hide_routine") !== false;
  const { data: repos = [] } = useTabQuery({ ...appQuery, select: (s) => s.repos.filter((r) => r.kind !== "backblaze") });
  const { data: here } = useTabQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo) });
  const { data: mounted = 0 } = useTabQuery({ ...mountsQuery, select: (all) => all.length });
  const { data, error, isFetching, refetch } = useTabQuery({ ...tasksQuery, refetchInterval: AGAIN });
  useRefresh(() => refetch());
  const [asked, setAsked] = useState(false);
  const [closed, setClosed] = useState(0);
  if (!data) return error ? <ViewError title={t("tasks:failed")} error={error} onRetry={() => void refetch()} /> : <Loading />;

  const status = STATUSES.find((s) => s === view.status) ?? "all";
  const text = view.q.trim().toLowerCase();
  const fits = (task: Task) => (!view.of || task.repo === view.of) && (!view.kind || task.kind === view.kind)
    && (status === "all" || (status === "failed" ? ["failed", "warning", "interrupted"].includes(task.status) : task.status === "running"))
    && (!hideRoutine || !task.routine || task.id === view.task) && (!text || `${task.description} ${task.error}`.toLowerCase().includes(text));
  const rows = data.tasks.filter(fits).map((task): Row => ({ ...task, ...figuresOf(task), open: () => change({ task: task.id }), what: whatOf(task), repoName: label(task.repo), seconds: secondsOf(task, now), percent: progressOf(task, now).percent }));
  const kinds = [...new Set(data.tasks.map((task) => task.kind).filter(Boolean))].toSorted();
  const refresh = async () => {
    setAsked(true);
    await refetch();
    setAsked(false);
  };
  const kept = data.history_days ? t("tasks:kept", { count: data.history_days }) : "";
  const items: ToolItem[] = [
    ...(phone || named ? [] : [{ id: "title", node: <h1 className="shrink-0 text-sm font-medium">{t("shell:tabs.tasks")}</h1> }]),
    { id: "status", choice: t("tasks:columns.status"), beside: true, testId: "tasks-status", value: status, choices: STATUSES.map((id) => ({ id, label: t(`tasks:show.${id}`) })), onChoose: (id) => change({ status: id }) },
    { id: "kind", choice: t("tasks:columns.kind"), testId: "tasks-kind", leaves: 4, value: view.kind, choices: [{ id: "", label: t("tasks:everyKind") }, ...kinds.map((id) => ({ id, label: id }))], onChoose: (kind) => change({ kind }) },
    { id: "of", choice: t("tasks:columns.repository"), testId: "tasks-repo", leaves: 3, value: view.of, choices: [{ id: "", label: t("tasks:everyRepo") }, ...repos.map((r) => ({ id: r.id, label: r.name }))], onChoose: (of) => change({ of }) },
    { id: "routine", check: t("tasks:hideRoutine"), tip: t("tasks:hideRoutineTip", { count: data.routine_seconds }), testId: "task-hide-routine", leaves: 5, on: hideRoutine, set: (on: boolean) => void savePrefs({ task_hide_routine: on }).catch(notifyFailure) },
    { id: "text", field: t("tasks:filter"), label: t("tasks:filterLabel"), hint: t("tasks:filterHint"), testId: "tasks-filter", width: "w-56", leaves: 2, value: view.q, set: (q: string) => change({ q }) },
    ...(kept ? [{ id: "kept", end: true, info: kept, text: kept, tip: t("tasks:keptTip"), leaves: 1 }] : []),
    { id: "help", end: true, node: <Help docs="tasks">{t("tasks:help")}</Help> },
    { id: "refresh", end: true, button: t("tasks:refresh"), icon: ArrowClockwise, tip: t("tasks:refreshTip"), busy: asked && isFetching, testId: "tasks-refresh", run: () => void refresh() },
  ];
  const { exportCsv, layout } = tableEntries(tasksTable, rows, { name: t("shell:tabs.tasks"), repo: here });
  const show = (task: string) => { if (task !== view.task) change({ task }); };
  return (
    <section className="flex h-full flex-col gap-2">
      <Toolbar items={items} menu={[exportCsv, layout]} label={t("shell:tabs.tasks")} />
      {mounted > 0 && <div className="shrink-0"><MountList /></div>}
      <Table spec={tasksTable} rows={rows} may={may} cleared={closed} onSelect={([row]) => { if (row) show(row.id); }} empty={data.tasks.length ? t("tasks:noMatch") : undefined} />
      {view.task && <OpenTask key={view.task} id={view.task} onClose={() => { change({ task: "" }); setClosed((n) => n + 1); }} />}
    </section>
  );
}
