import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { useView } from "@/address/view";
import { actionFor } from "@/actions/action";
import { crumbsOf, driveRoot, joinPath, useVolumes, type Volumes } from "@/data/backblaze";
import { usePermissions } from "@/data/permissions";
import { useTabQuery } from "@/data/tabQuery";
import { useIsPhone } from "@/look/layout";
import { savePrefs, usePref } from "@/state/prefs";
import { Breadcrumbs } from "@/ui/Breadcrumbs";
import { notifyFailure } from "@/ui/notice";
import { NOTHING, type TableSpec } from "@/ui/table/columns";
import { Table } from "@/ui/table/Table";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import { ViewError } from "@/ui/ViewError";
import { openAction, type Thing, thingActions } from "./actions";
import { type BackupState, filesText, statePill, useTableEntries } from "./parts";
import { EVERY_DRIVE, openInTree, TREE } from "./places";
import { type DriveTotals, type Entry, folderQuery, overviewQuery } from "./queries";

interface Row extends Thing {
  state: BackupState;
  total: number;
  share: number;
  backed: number;
  excluded: number;
  files: number;
  rule: string | null;
}

function withShares(rows: Omit<Row, "share">[]): Row[] {
  const all = rows.reduce((sum, r) => sum + r.total, 0) || 1;
  return rows.map((r) => ({ ...r, share: (100 * r.total) / all }));
}
const fromEntry = (v: Volumes, folder: string) => (e: Entry): Omit<Row, "share"> => ({
  path: joinPath(v, folder, e.name), name: e.name, folder: e.is_dir, state: e.status, total: e.backed_bytes + e.excluded_bytes,
  backed: e.backed_bytes, excluded: e.excluded_bytes, files: e.total_files, rule: e.excl_rule,
});
/** The drives themselves, in the place of folders. */
const fromDrive = (d: DriveTotals): Omit<Row, "share"> => ({
  path: d.root, name: d.label, folder: true, state: "drive", total: d.backed_bytes + d.excluded_bytes, backed: d.backed_bytes, excluded: d.excluded_bytes, files: d.total, rule: null,
});

function treeTable(repo: string, v: Volumes, drives: boolean): TableSpec<Row> {
  const { ruleFolder, ruleName, ruleFile, inSearch } = thingActions(repo, v);
  const same = (row: Row): Thing => row;
  const into = (row: Row) => { if (row.folder) openInTree(repo, row.path); };
  return {
    id: "bz-tree", rowId: (r) => r.path, sort: drives ? { column: "name", descending: false } : { column: "total", descending: true }, select: "one", empty: "backblaze:empty", open: into,
    actions: [openAction<Row>(into, (r) => r.folder), ...[ruleFolder, ruleName, ruleFile, inSearch].map((a) => actionFor(a, same))],
    copy: { path: (r) => r.path },
    columns: [
      { id: "name", title: "backblaze:columns.name", card: "title", grows: true, min: 16, max: 200, cell: { kind: "name", value: (r) => r.name, folder: (r) => r.folder } },
      { id: "status", title: "backblaze:columns.status", card: "note", cell: { kind: "pills", value: (r) => [statePill(r.state)] }, sort: { by: "value", key: (r) => r.state } },
      { id: "total", title: "backblaze:columns.total", card: "value", min: 5.5, cell: { kind: "size", value: (r) => r.total } },
      { id: "share", title: "backblaze:columns.share", min: 4, cell: { kind: "percent", value: (r) => r.share } },
      { id: "backed", title: "backblaze:columns.backedUp", min: 5.5, cell: { kind: "size", value: (r) => r.backed } },
      { id: "excluded", title: "backblaze:columns.excluded", min: 5.5, cell: { kind: "size", value: (r) => r.excluded } },
      { id: "files", title: "backblaze:columns.files", card: "note", cardText: (r) => filesText(r.files), cell: { kind: "count", value: (r) => r.files } },
      { id: "rule", title: "backblaze:columns.excludedBy", min: 9, max: 22, cell: { kind: "text", value: (r) => r.rule || NOTHING } },
    ],
  };
}

const NO_ROWS: Row[] = [];

/** Backblaze's folders one at a time, with what it backs up and what it leaves out. */
export function Tree({ repo }: { repo: string }) {
  const { t } = useTranslation(["backblaze", "shell"]);
  const volumes = useVolumes(repo);
  const may = usePermissions(repo);
  const phone = useIsPhone();
  const [view, change] = useView(repo, "tree", TREE);
  const saved = String(usePref("bz_tree_drive") ?? "");
  const known = (d: string) => d === EVERY_DRIVE || volumes.drives.some((x) => x.drive === d);
  const drive = [view.drive, saved].find((d) => d && known(d)) ?? volumes.drives[0]?.drive ?? "";
  const every = drive === EVERY_DRIVE;
  const folder = view.folder || (every || !drive ? "" : driveRoot(volumes, drive));
  const listed = useTabQuery({ ...folderQuery(repo, folder), enabled: folder !== "" });
  const top = useTabQuery({ ...overviewQuery(repo), enabled: folder === "" });
  const asked = folder ? listed : top;
  const drives = folder === "";
  const spec = useMemo(() => treeTable(repo, volumes, drives), [repo, volumes, drives]);
  const rows = folder ? (listed.data ? withShares(listed.data.children.map(fromEntry(volumes, listed.data.prefix))) : NO_ROWS) : withShares((top.data?.rows ?? []).map(fromDrive));
  const menu = useTableEntries(repo, spec, rows, t("shell:tabs.tree"));
  if (asked.error && !asked.data) return <ViewError title={t("failed")} error={asked.error} onRetry={() => void asked.refetch()} />;
  const crumbs = [...(every ? [{ id: "", label: t("allDrives") }] : []), ...crumbsOf(volumes, folder).map((c) => ({ id: c.path, label: c.label }))];
  const path = <Breadcrumbs crumbs={crumbs} onOpen={(to) => openInTree(repo, to)} />;
  const items: ToolItem[] = [
    {
      id: "drive", choice: t("columns.drive"), testId: "bz-drive", value: drive, choices: [{ id: EVERY_DRIVE, label: t("allDrives") }, ...volumes.drives.map((d) => ({ id: d.drive, label: d.root }))],
      onChoose: (next) => { savePrefs({ bz_tree_drive: next }).catch(notifyFailure); change({ drive: next, folder: "" }); },
    },
    ...(phone ? [] : [{ id: "path", least: 13, node: path }]),
    { id: "note", end: true, leaves: 1, info: t("tree.note"), text: t("tree.note") },
  ];
  return (
    <section className="flex h-full flex-col gap-2">
      <Toolbar items={items} menu={menu} label={t("shell:tabs.tree")} />
      {phone && path}
      <Table spec={spec} rows={rows} may={may} about={folder} waiting={asked.isPlaceholderData || asked.isPending} />
    </section>
  );
}
