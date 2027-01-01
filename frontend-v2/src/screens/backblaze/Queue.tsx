import { ArrowsInLineVertical } from "@phosphor-icons/react";
import { useTranslation } from "react-i18next";
import { driveLabel, useCollapsedFolders, useVolumes } from "@/data/backblaze";
import { usePermissions } from "@/data/permissions";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { useIsPhone } from "@/look/layout";
import { savePrefs, usePref } from "@/state/prefs";
import { notifyFailure } from "@/ui/notice";
import type { TableSpec } from "@/ui/table/columns";
import { Table } from "@/ui/table/Table";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import { ViewError } from "@/ui/ViewError";
import { filesText, useTableEntries } from "./parts";
import { type QueueFolder, queueQuery } from "./queries";

const DEPTHS = ["1", "2", "3", "4", "5", "6", "7", "8"];

const table: TableSpec<QueueFolder> = {
  id: "bz-queue", rowId: (r) => r.folder, sort: { column: "bytes", descending: true }, select: "one", empty: "backblaze:empty", actions: [], copy: { path: (r) => r.folder },
  columns: [
    { id: "folder", title: "backblaze:columns.folder", card: "title", grows: true, min: 20, max: 200, cell: { kind: "path", value: (r) => r.folder } },
    { id: "files", title: "backblaze:columns.files", card: "note", cardText: (r) => filesText(r.files), cell: { kind: "count", value: (r) => r.files } },
    { id: "bytes", title: "backblaze:columns.size", card: "value", cell: { kind: "size", value: (r) => r.bytes } },
  ],
};
const NO_ROWS: readonly QueueFolder[] = [];

/** What Backblaze is about to upload, from its own queue. */
export function Queue({ repo }: { repo: string }) {
  const { t } = useTranslation(["backblaze", "shell"]);
  const volumes = useVolumes(repo);
  const may = usePermissions(repo);
  const phone = useIsPhone();
  const depth = Number(usePref("bz_queue_depth") ?? 1);
  const collapse = usePref("bz_queue_collapse") !== false;
  const canCollapse = useCollapsedFolders().length > 0;
  const { data, error, refetch, isPlaceholderData } = useTabQuery(queueQuery(repo, { depth, collapse }));
  const rows = data?.by_folder ?? NO_ROWS;
  const menu = useTableEntries(repo, table, rows, t("shell:tabs.queue"));
  if (!data) return error ? <ViewError title={t("failed")} error={error} onRetry={() => void refetch()} /> : null;
  const save = (changed: Record<string, unknown>) => void savePrefs(changed).catch(notifyFailure);
  const howMuch = (files: number, bytes: number) => t("files", { count: files, n: format.count(files), size: format.size(bytes) });
  const all = howMuch(data.total_files, data.total_bytes);
  const updated = data.updated ? t("queue.updated", { when: format.ago(data.updated) }) : "";
  const items: ToolItem[] = [
    ...(phone ? [] : [{ id: "title", node: <h2 className="shrink-0 text-sm font-medium">{t("queue.title")}</h2> }]),
    { id: "total", text: all, info: <span className="text-sm text-fg" data-field="queue-total">{all}</span> },
    ...(updated ? [{ id: "updated", text: updated, info: updated, leaves: 1 }] : []),
    { id: "depth", end: true, choice: t("depth.folder"), tip: t("depth.folder"), testId: "bz-depth", leaves: 3, value: String(depth), onChoose: (id) => save({ bz_queue_depth: Number(id) }),
      choices: DEPTHS.map((id) => ({ id, label: t("depth.folderValue", { depth: id }) })) },
    ...(canCollapse ? [{ id: "collapse", end: true, button: t("collapse.label"), icon: ArrowsInLineVertical, tip: t("collapse.tip"), on: collapse, leaves: 2, run: () => save({ bz_queue_collapse: !collapse }) }] : []),
  ];
  return (
    <section className="flex h-full flex-col gap-2">
      <Toolbar items={items} menu={menu} label={t("shell:tabs.queue")} />
      {!data.has_list && !data.total_files && data.left_files > 0 && <p role="note" className="shrink-0 text-sm">{t("queue.noList", { left: howMuch(data.left_files, data.left_bytes) })}</p>}
      <ul className="flex shrink-0 flex-wrap gap-2 text-xs empty:hidden">
        {data.by_drive.map((d) => (
          <li key={d.drive ?? ""} data-field={`queue-${d.drive ?? ""}`} className="rounded border border-bd-soft px-2 py-1 tabular-nums">{driveLabel(volumes, d.drive)} {format.count(d.files)} · {format.size(d.bytes ?? 0)}</li>
        ))}
      </ul>
      <Table spec={table} rows={rows} may={may} waiting={isPlaceholderData} />
    </section>
  );
}
