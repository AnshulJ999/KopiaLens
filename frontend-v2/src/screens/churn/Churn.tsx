import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { appQuery } from "@/data/app";
import { useSourceName } from "@/data/owners";
import { usePermissions } from "@/data/permissions";
import { useRefresh } from "@/data/refresh";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { useIsPhone } from "@/look/layout";
import { savePrefs, usePref } from "@/state/prefs";
import { Help } from "@/ui/Help";
import { Loading } from "@/ui/Loading";
import type { MenuEntry } from "@/ui/menu/entries";
import { notifyFailure } from "@/ui/notice";
import type { TableSpec } from "@/ui/table/columns";
import { tableEntries } from "@/ui/table/menu";
import { Table } from "@/ui/table/Table";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import { ViewError } from "@/ui/ViewError";
import { askAnew, type Churn as Answer, churnQuery, DAYS, DEPTHS, useStored, VIEWS } from "./data";
import { added, type FolderRow, folderTable, type SourceRow, sourceTable, type TypeRow, typeTable } from "./tables";

/** "21.62 GB new (24.10 GB counted per path) · 3,120 files · 9,480 versions · as of 2 hours ago" */
function useLine(data: Answer | undefined): string {
  const { t } = useTranslation("churn");
  if (!data) return "";
  const { total_bytes_deduped: grown, total_bytes: counted, total_files: files, total_versions: versions, cached, computed_at: at } = data;
  return [
    t("line.new", { size: format.size(grown), counted: format.size(counted) }), t("line.files", { count: files, shown: format.count(files) }), t("line.versions", { count: versions, shown: format.count(versions) }),
    ...(cached && at ? [t("line.asOf", { when: format.ago(at) })] : []),
  ].join(" · ");
}

export function Churn({ repo }: { repo: string }) {
  const { t } = useTranslation(["churn", "shell"]);
  const client = useQueryClient();
  const phone = useIsPhone();
  const may = usePermissions(repo);
  const sourceName = useSourceName(repo);
  const saved = [usePref("churn_view"), String(usePref("churn_days") ?? ""), String(usePref("churn_depth") ?? "")] as const;
  const view = VIEWS.find((v) => v === saved[0]) ?? "folder";
  const days = DAYS.find((d) => d === saved[1]) ?? "30";
  const depth = DEPTHS.find((d) => d === saved[2]) ?? "4";
  const { data: here } = useTabQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo) });
  const query = churnQuery(repo, days, depth);
  const { data, error, isPlaceholderData, refetch } = useTabQuery(query);
  const recompute = useMutation({ mutationFn: () => askAnew(repo, days, depth), onSuccess: (fresh) => client.setQueryData(query.queryKey, fresh), onError: notifyFailure });
  useRefresh(async () => client.setQueryData(query.queryKey, await askAnew(repo, days, depth)));
  const { stored, onVisible } = useStored(repo);
  const folders = useMemo(() => folderTable(repo), [repo]);
  const sources = useMemo(() => sourceTable(repo), [repo]);
  const types = useMemo(() => typeTable(repo), [repo]);
  const line = useLine(data);
  if (!data) return error ? <ViewError title={t("churn:failed")} error={error} onRetry={() => void refetch()} /> : <Loading />;

  const save = (changed: Record<string, unknown>) => void savePrefs(changed).catch(notifyFailure);
  const items: ToolItem[] = [
    ...(phone ? [] : [{ id: "title", node: <h2 className="shrink-0 text-sm font-medium">{t("shell:tabs.churn")}</h2> }]),
    { id: "view", choice: t("churn:view.label"), beside: true, testId: "churn-view", value: view, choices: VIEWS.map((id) => ({ id, label: t(`churn:view.${id}`) })), onChoose: (id) => save({ churn_view: id }) },
    { id: "days", choice: t("churn:days.label"), tip: t("churn:days.label"), testId: "churn-days", leaves: 3, value: days, choices: DAYS.map((id) => ({ id, label: t(`churn:days.${id}`) })), onChoose: (id) => save({ churn_days: Number(id) }) },
    ...(view === "folder" ? [{
      id: "depth", choice: t("churn:depth.label"), before: t("churn:depth.label"), tip: t("churn:depth.tip"), testId: "churn-depth", leaves: 2, value: depth, choices: DEPTHS.map((id) => ({ id, label: id })), onChoose: (id: string) => save({ churn_depth: Number(id) }),
    }] : []),
    { id: "line", end: true, info: line, text: line, leaves: 1 },
    { id: "help", end: true, node: <Help docs="churn">{t("churn:help")}</Help> },
  ];
  const waiting = isPlaceholderData || recompute.isPending;
  const show = <Row,>(spec: TableSpec<Row>, rows: readonly Row[], seen?: (rows: Row[]) => void) => {
    const { exportCsv, layout } = tableEntries(spec, rows, { name: t("shell:tabs.churn"), repo: here, about: `${view}-${days}d`, as: "churn" });
    const menu: MenuEntry[] = [{ id: "recompute", label: t("churn:recompute"), off: recompute.isPending ? t("churn:recomputing") : null, run: () => recompute.mutate() }, exportCsv, layout];
    return (
      <section className="flex h-full flex-col gap-2">
        <Toolbar items={items} menu={menu} label={t("shell:tabs.churn")} />
        <Table spec={spec} rows={rows} may={may} about={view} waiting={waiting} {...(seen && { onVisible: seen })} />
      </section>
    );
  };
  const n = Number(days);
  if (view === "source") return show(sources, data.by_source.map((r): SourceRow => ({ ...added(r, n), name: sourceName(r.source) })));
  if (view === "ext") return show(types, data.by_ext.map((r): TypeRow => added(r, n)));
  return show(folders, data.by_folder.map((r): FolderRow => ({ ...added(r, n), stored: stored[r.folder] })), onVisible);
}
