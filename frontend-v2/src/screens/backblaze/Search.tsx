import { DownloadSimple, GridFour } from "@phosphor-icons/react";
import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { useView } from "@/address/view";
import { appUrl } from "@/boot";
import { useVolumes, type Volumes } from "@/data/backblaze";
import { usePermissions } from "@/data/permissions";
import { shortNameNow } from "@/data/repoNames";
import { useTabQuery } from "@/data/tabQuery";
import { exportName } from "@/format/exportName";
import * as format from "@/format/format";
import { showFile } from "@/panels/backblaze/FileDetails";
import { LateInput } from "@/ui/parts";
import { NOTHING, type TableSpec } from "@/ui/table/columns";
import { Pager, TableLine } from "@/ui/table/Pager";
import { Table } from "@/ui/table/Table";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import { ViewError } from "@/ui/ViewError";
import { useWordChoice, useWords } from "@/screens/search/saved";
import { fileActions } from "./actions";
import { driveColumn } from "./drives";
import { filesText, statePill, useTableEntries } from "./parts";
import { listFolder, SEARCH, type SearchView } from "./places";
import { type FolderGroup, foldersQuery, type FoundFile, searchQuery } from "./queries";

const SIZES = ["100", "200", "500", "1000", "2000", "5000", "10000", "Infinite"];
const ALL_AT_ONCE = 100_000;
const STATES = ["all", "backed", "excluded"] as const;

export const filesTable = (repo: string, v: Volumes): TableSpec<FoundFile> => ({
  id: "bz-search", rowId: (r) => r.full_path, sort: { column: "size", descending: true }, order: "given", select: "one", empty: "backblaze:empty",
  open: (row) => showFile(repo, v, row), actions: fileActions(repo, v), copy: { path: (r) => r.full_path },
  columns: [
    { id: "path", title: "backblaze:columns.path", card: "title", grows: true, min: 20, max: 200, sort: { by: "server", name: "path" }, cell: { kind: "path", files: true, value: (r) => r.full_path, mark: (r) => !r.excluded } },
    { id: "size", title: "backblaze:columns.size", card: "value", min: 5.5, sort: { by: "server", name: "size" }, cell: { kind: "size", value: (r) => r.size } },
    { id: "ext", title: "backblaze:columns.ext", min: 4, sort: { by: "server", name: "ext" }, cell: { kind: "text", value: (r) => r.ext || NOTHING } },
    { id: "status", title: "backblaze:columns.status", card: "note", sort: false, cell: { kind: "pills", value: (r) => [statePill(r.excluded ? "excluded" : "backed")] } },
    { id: "rule", title: "backblaze:columns.excludedBy", card: "note", sort: false, min: 10, max: 22, cell: { kind: "text", value: (r) => r.excl_rule || NOTHING } },
    { ...driveColumn<FoundFile>(v), sort: { by: "server", name: "drive" } },
  ],
});

const groupsTable = (repo: string): TableSpec<FolderGroup> => ({
  id: "bz-folders", rowId: (r) => r.folder, sort: { column: "bytes", descending: true }, select: "one", empty: "backblaze:empty", actions: [], copy: { path: (r) => r.folder }, open: (r) => listFolder(repo, r.folder),
  columns: [
    { id: "folder", title: "backblaze:columns.folder", card: "title", grows: true, min: 20, max: 200, cell: { kind: "name", value: (r) => r.folder, folder: () => true } },
    { id: "files", title: "backblaze:columns.files", card: "note", cardText: (r) => filesText(r.files), min: 7, cell: { kind: "count", value: (r) => r.files } },
    { id: "bytes", title: "backblaze:columns.size", card: "value", min: 7.5, cell: { kind: "size", value: (r) => r.bytes } },
  ],
});

const NO_FILES: readonly FoundFile[] = [];
const NO_FOLDERS: readonly FolderGroup[] = [];

/** Finds files in Backblaze's lists, whether it backs them up or not. */
export function Search({ repo }: { repo: string }) {
  const { t } = useTranslation(["backblaze", "shell", "table"]);
  const volumes = useVolumes(repo);
  const may = usePermissions(repo);
  const [view, set] = useView(repo, "search", SEARCH);
  // Anything but another page starts over at the first one.
  const change = (part: Partial<SearchView>) => set({ page: 1, ...part });
  const all = view.size === "Infinite";
  const limit = all ? ALL_AT_ONCE : Number(view.size) || 500;
  const page = all ? 1 : Math.max(1, view.page);
  const filters = { q: view.q, words: useWords(), drive: view.drive || undefined, status: view.status, ext: view.ext || undefined, ext_exclude: view.hide || undefined };
  const order = { sort: view.sort, direction: view.down ? "desc" : "asc" };
  const files = useTabQuery({ ...searchQuery(repo, { ...filters, ...order, limit, offset: (page - 1) * limit }), enabled: !view.folders });
  const groups = useTabQuery({ ...foldersQuery(repo, { ...filters, depth: 2, top: 500 }), enabled: view.folders });
  const asked = view.folders ? groups : files;
  const wordChoice = useWordChoice(() => change({}));
  const spec = useMemo(() => filesTable(repo, volumes), [repo, volumes]);
  const byFolder = useMemo(() => groupsTable(repo), [repo]);
  const found = files.data?.rows ?? NO_FILES;
  const folders = groups.data?.rows ?? NO_FOLDERS;
  const name = t("shell:tabs.search");
  const [, , fileLayout] = useTableEntries(repo, spec, found, name);
  const folderMenu = useTableEntries(repo, byFolder, folders, name);
  if (asked.error && !asked.data) return <ViewError title={t("failed")} error={asked.error} onRetry={() => void asked.refetch()} />;

  // Every match, not only this page: the server writes that file itself.
  const exportAll = () => {
    const query = new URLSearchParams({ ...order, filename: exportName("search", { about: view.q.trim(), repo: shortNameNow(repo) }) });
    for (const [key, value] of Object.entries(filters)) if (value) query.set(key, value);
    window.open(appUrl(`/api/backblaze/export?${query}`), "_blank", "noopener");
  };
  const [folderCsv] = folderMenu;
  const exportNow = view.folders && typeof folderCsv === "object" && "run" in folderCsv ? folderCsv.run : exportAll;
  const field = (id: "ext" | "hide", warn = false): ToolItem => ({
    id, field: t(`search.${id}`), label: t(`search.${id}Label`), hint: t(`search.${id}`), tip: t(`search.${id}Label`), testId: `bz-search-${id}`,
    width: warn ? "w-36 border-warn-bd" : "w-36", leaves: id === "ext" ? 4 : 3, value: view[id], set: (text: string) => change({ [id]: text }),
  });
  const items: ToolItem[] = [
    { id: "box", least: 12, most: 22, node: <LateInput type="search" value={view.q} onCommit={(q) => change({ q })} wait={300} placeholder={t("search.box")} title={t("shell:header.searchTip")} aria-label={t("search.box")}
      data-testid="search-box" className="h-(--ctl-h) bg-surface phone:h-10" /> },
    { id: "drive", choice: t("columns.drive"), testId: "bz-drive", leaves: 6, value: view.drive, onChoose: (drive) => change({ drive }),
      choices: [{ id: "", label: t("allDrives") }, ...volumes.drives.map((d) => ({ id: d.drive, label: d.label }))] },
    { id: "status", choice: t("columns.status"), testId: "bz-status", leaves: 5, value: view.status, onChoose: (status) => change({ status }), choices: STATES.map((id) => ({ id, label: t(`search.status.${id}`) })) },
    field("ext"), field("hide", true),
    { id: "folders", button: t("search.byFolder"), icon: GridFour, tip: t("search.byFolderTip"), testId: "bz-by-folder", leaves: 2, on: view.folders, run: () => change({ folders: !view.folders }) },
    { id: "csv", button: t("search.csv"), icon: DownloadSimple, tip: t("search.csvTip"), testId: "export-csv", leaves: 1, run: exportNow },
  ];
  const total = files.data?.total ?? 0;
  const pages = all ? 1 : Math.max(1, Math.ceil(total / limit));
  const line = view.folders ? groups.data && t("search.folders", { count: folders.length, n: format.count(folders.length), depth: groups.data.depth })
    : files.data && t("search.results", { count: total, n: format.count(total) });
  const waiting = asked.isPlaceholderData || asked.isPending;
  return (
    <section className="flex h-full flex-col gap-2">
      <Toolbar items={items} menu={[...(view.folders ? folderMenu.slice(2) : fileLayout ? [fileLayout] : []), "line", ...wordChoice]} label={name} />
      <TableLine end={!view.folders && files.data && (
        <Pager page={page} pages={pages} onPage={(next) => change({ page: next })} size={view.size} sizes={SIZES.map((id) => ({ id, label: id === "Infinite" ? t("search.infinite") : id }))} onSize={(size) => change({ size })} />
      )}>{line}</TableLine>
      {view.folders
        ? <Table key="folders" spec={byFolder} rows={folders} may={may} waiting={waiting} />
        : <Table key="files" spec={spec} rows={found} may={may} about={JSON.stringify([filters, order, page])} waiting={waiting}
          sort={{ column: view.sort, descending: view.down }} onSort={({ column, descending }) => change({ sort: column, down: descending })}
          empty={<div className="flex flex-col items-center gap-1">{t("empty")}{files.data?.typed?.unread.map((text) => <span key={text} className="text-xs text-muted">{t("search.unread", { text })}</span>)}</div>} />}
    </section>
  );
}
