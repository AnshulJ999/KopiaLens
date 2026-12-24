import { ArrowClockwise } from "@phosphor-icons/react";
import { type QueryKey, useIsFetching, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useView } from "@/address/view";
import { appQuery } from "@/data/app";
import { appKey } from "@/data/areas";
import { usePermissions } from "@/data/permissions";
import { useRepoLabel } from "@/data/repoNames";
import { useDesign } from "@/look/design";
import { useIsPhone } from "@/look/layout";
import { useRefresh } from "@/data/refresh";
import { useTabQuery } from "@/data/tabQuery";
import { savePrefs, usePref } from "@/state/prefs";
import { cn } from "@/ui/cn";
import { Help } from "@/ui/Help";
import type { MenuEntry } from "@/ui/menu/entries";
import { notifyFailure, useNotices } from "@/ui/notice";
import { Note } from "@/ui/parts";
import { Settling } from "@/ui/Settling";
import type { TableSpec } from "@/ui/table/columns";
import { tableEntries } from "@/ui/table/menu";
import { Table } from "@/ui/table/Table";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import { AppLog } from "./AppLog";
import { appLogQuery, auditQuery, type Group, GROUPS, indexRunsQuery, LEVELS, LOGS, pastJobsQuery, type View, VIEWS } from "./data";
import { type AuditRow, auditTable, type JobRow, jobsTable, type NoticeRow, noticesTable, numbered, type RunRow, runsTable } from "./tables";

/** The rows of the open section. The others are asked for once they are looked at. */
function useSection(view: View, of: string, groups: readonly Group[]) {
  const label = useRepoLabel();

  const nameOf = (repo: string | null | undefined) => (repo ? label(repo) : "");
  const isOf = ({ repo }: { repo?: string | null }) => !of || repo === of;
  const audit = useTabQuery({ ...auditQuery(of, groups), enabled: view === "audit" });
  const jobs = useTabQuery({ ...pastJobsQuery, enabled: view === "activity" });
  const runs = useTabQuery({ ...indexRunsQuery, enabled: view === "indexing" });
  const notices = useNotices((s) => s.notices);
  return {
    counts: audit.data?.counts,
    audit: { ...audit, rows: numbered((audit.data?.records ?? []).filter(isOf), (r) => `${r.ts}|${r.action}`, (r, id): AuditRow => ({ ...r, id, repoName: nameOf(r.repo) })) },
    jobs: { ...jobs, rows: (jobs.data ?? []).filter(isOf).map((j): JobRow => ({ ...j, repoName: nameOf(j.repo) })) },
    runs: { ...runs, rows: numbered((runs.data ?? []).filter(isOf), (r) => `${r.ts}|${r.repo}`, (r, id): RunRow => ({ ...r, id, repoName: nameOf(r.repo) })) },
    notices: numbered(notices, (n) => String(n.at), (n, id): NoticeRow => ({ ...n, id })),
  };
}

const KEYS: Record<View, QueryKey> = { audit: appKey("logs", "audit"), activity: pastJobsQuery.queryKey, indexing: indexRunsQuery.queryKey, app: appKey("logs", "app"), notices: appKey("logs", "notices") };

/** What KopiaLens did, for every repository: its changes, jobs, index runs, its own log, and the messages this window showed. */
export function Logs({ repo }: { repo: string }) {
  const { t } = useTranslation(["logs", "shell", "common"]);
  const client = useQueryClient();
  const phone = useIsPhone();
  const may = usePermissions(repo);
  const [at, change] = useView(repo, "logs", LOGS);
  const view = VIEWS.find((v) => v === at.view) ?? "audit";
  const saved = usePref("audit_groups");
  const groups = Array.isArray(saved) ? GROUPS.filter((g) => saved.includes(g)) : (["changes"] as const);
  const small = useDesign<"small" | "table">("logstext", "small") === "small";
  const { data: repos = [] } = useTabQuery({ ...appQuery, select: (s) => s.repos });
  const section = useSection(view, at.of, groups);
  const { data: hasDebug = false } = useTabQuery({ ...appLogQuery(at.file, at.level), enabled: view === "app", select: (log) => log.debug_available });
  const [asked, setAsked] = useState(false);
  const reading = useIsFetching({ queryKey: KEYS[view] }) > 0;
  const readAgain = () => client.invalidateQueries({ queryKey: KEYS[view] });
  useRefresh(readAgain);
  const refresh = async () => {
    setAsked(true);
    await readAgain();
    setAsked(false);
  };
  const toggle = (group: Group) => void savePrefs({ audit_groups: (groups as readonly Group[]).includes(group) ? groups.filter((g) => g !== group) : [...groups, group] }).catch(notifyFailure);
  const chips: ToolItem[] = GROUPS.map((id, i) => {
    const count = section.counts?.[id];
    return { id: `group-${id}`, button: count === undefined ? t(`logs:groups.${id}`) : `${t(`logs:groups.${id}`)} ${count}`, tip: t(`logs:groupTips.${id}`), testId: `audit-chip-${id}`, leaves: 6 - i, chip: true, on: (groups as readonly Group[]).includes(id), run: () => toggle(id) };
  });
  const items: ToolItem[] = [
    ...(phone ? [] : [{ id: "title", node: <h1 className="shrink-0 text-sm font-medium">{t("shell:tabs.logs")}</h1> }]),
    { id: "view", choice: t("logs:section"), beside: !phone, testId: "logs-view", value: view, choices: VIEWS.map((id) => ({ id, label: t(`logs:views.${id}`) })), onChoose: (id) => change({ view: id }) },
    ...(view === "audit" || view === "activity" || view === "indexing"
      ? [{ id: "of", choice: t("logs:columns.repo"), testId: "logs-repo", leaves: 2, value: at.of, choices: [{ id: "", label: t("logs:everyRepo") }, ...repos.map((r) => ({ id: r.id, label: r.name }))], onChoose: (of: string) => change({ of }) }] : []),
    ...(view === "audit" ? chips : []),
    ...(view === "app" ? [
      { id: "level", choice: t("logs:app.level"), testId: "logs-level", leaves: 3, value: at.level, choices: LEVELS.map((id) => ({ id, label: t(`logs:app.${id}`) })), onChoose: (level: string) => change({ level }) },
      ...(!hasDebug && at.file !== "debug" ? [] : [{ id: "file", choice: t("logs:app.file"), testId: "logs-file", leaves: 2, value: at.file, choices: (["app", "debug"] as const).map((id) => ({ id, label: t(`logs:app.files.${id}`) })), onChoose: (file: string) => change({ file }) }]),
    ] : []),
    { id: "help", end: true, node: <Help docs="logs">{t("logs:help")}</Help> },
    ...(view === "notices" ? [] : [{ id: "refresh", end: true, button: t("logs:refresh"), icon: ArrowClockwise, busy: asked && reading, testId: "logs-refresh", run: () => void refresh() }]),
  ];
  const show = <Row,>(spec: TableSpec<Row>, rows: readonly Row[], asking?: { error: Error | null; isPending: boolean }) => {
    const { exportCsv, layout } = tableEntries(spec, rows, { name: t(`logs:views.${view}`), repo: undefined, as: spec.id });
    const menu: MenuEntry[] = [exportCsv, layout];
    const empty = asking?.error ? <span role="alert" className="text-danger">{asking.error.message}</span> : undefined;
    return { menu, body: <Table key={small ? "small" : "table"} spec={spec} rows={rows} may={may} waiting={!!asking?.isPending} empty={empty} /> };
  };
  const { menu, body } = view === "audit" ? show(auditTable, section.audit.rows, section.audit)
    : view === "activity" ? show(jobsTable, section.jobs.rows, section.jobs)
      : view === "indexing" ? show(runsTable, section.runs.rows, section.runs)
        : view === "notices" ? show(noticesTable, section.notices) : { menu: [], body: <AppLog file={at.file} level={at.level} small={small} /> };
  return (
    <section className={cn("flex h-full flex-col gap-2", small && "kl-small-table")}>
      <Toolbar items={items} menu={menu} label={t("shell:tabs.logs")} />
      <Settling id={view} className="flex min-h-0 flex-1 flex-col gap-2">
        <Note className="shrink-0">{t(`logs:notes.${view}`)}</Note>
        {body}
      </Settling>
    </section>
  );
}
