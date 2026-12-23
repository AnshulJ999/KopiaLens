import { ClockCounterClockwise, Copy, Flask, Info, MagnifyingGlass, TreeStructure } from "@phosphor-icons/react";
import { type Action, actionFor } from "@/actions/action";
import { excludeDelete, remove } from "@/actions/changes";
import { copyPath, details, inSearch, openDetails } from "@/actions/files";
import type { Item } from "@/actions/holders";
import { openTab } from "@/address/view";
import { folderKey, folderOf } from "@/data/owners";
import * as format from "@/format/format";
import { simulateSource } from "@/screens/snapshots/place";
import { say } from "@/text/text";
import { copyText } from "@/ui/copy";
import { type Column, later, NOTHING, type TableSpec, type Value } from "@/ui/table/columns";
import type { Churn } from "./data";

/** What a folder, a source or a file type added in the time that is looked at. */
interface Added {
  bytes: number;
  logical: number;
  files: number;
  versions: number;
  size_now?: number;
  physical_latest?: number;
  perDay: number;
  /** How often the average file was written again. */
  rewrite: number;
}
export type FolderRow = Churn["by_folder"][number] & Added & { stored: Value<number> };
export type SourceRow = Churn["by_source"][number] & Added & { name: string };
export type TypeRow = Churn["by_ext"][number] & Added;

export const added = <Row extends { bytes: number; files: number; versions: number }>(row: Row, days: number): Row & { perDay: number; rewrite: number } =>
  ({ ...row, perDay: row.bytes / days, rewrite: row.files ? row.versions / row.files : 0 });

const OFTEN = 5;

const figures = <Row extends Added>(): Column<Row>[] => [
  { id: "bytes", title: "churn:columns.bytes", tip: "churn:tips.bytes", card: "value", min: 6, cell: { kind: "size", value: (r) => r.bytes } },
  { id: "per_day", title: "churn:columns.perDay", tip: "churn:tips.perDay", card: "note", align: "end", min: 6, raw: (r) => Math.round(r.perDay),
    cell: { kind: "text", value: (r) => say({ key: "churn:perDay", values: { size: format.size(r.perDay < 1000 ? Math.round(r.perDay) : r.perDay) } }) }, sort: { by: "value", key: (r) => r.perDay } },
  { id: "versions", title: "churn:columns.versions", tip: "churn:tips.versions", cell: { kind: "count", value: (r) => r.versions } },
  { id: "rewrite", title: "churn:columns.rewrite", tip: "churn:tips.rewrite",
    cell: { kind: "ratio", value: (r) => r.rewrite, tone: (r) => (r.rewrite >= OFTEN ? "warn" : undefined), tip: (r) => (r.rewrite >= OFTEN ? say({ key: "churn:tips.often" }) : null) } },
  { id: "files", title: "churn:columns.files", cell: { kind: "count", value: (r) => r.files } },
  { id: "logical", title: "churn:columns.logical", tip: "churn:tips.logical", min: 5.5, cell: { kind: "size", value: (r) => r.logical } },
  { id: "size_now", title: "churn:columns.sizeNow", tip: "churn:tips.sizeNow", min: 5.5, cell: { kind: "size", value: (r) => r.size_now ?? NOTHING } },
  { id: "physical_latest", title: "churn:columns.physical", tip: "churn:tips.physical", min: 5.5, cell: { kind: "size", value: (r) => r.physical_latest ?? NOTHING } },
];

export function folderTable(repo: string): TableSpec<FolderRow> {
  const itemOf = (row: FolderRow): Item => ({ repo, path: row.folder, folder: true, source: null });
  return {
    id: "churn-folder", rowId: (r) => r.folder, sort: { column: "bytes", descending: true }, select: "one", empty: "churn:empty", open: (row) => void openDetails(itemOf(row)),
    actions: [details, inSearch, null, excludeDelete, remove, null, copyPath].map((a) => a && actionFor(a, itemOf)),
    columns: [
      { id: "folder", title: "churn:columns.folder", card: "title", grows: true, min: 16, max: 70, cell: { kind: "name", value: (r) => r.folder, folder: () => true } },
      ...figures<FolderRow>(),
      { id: "physical_all", title: "churn:columns.stored", tip: "churn:tips.storedOnScreen", min: 6, cell: { kind: "size", value: (r) => later(r.stored) }, sort: { by: "value", missing: "last" } },
      { id: "source_count", title: "churn:columns.sources", tip: "churn:tips.sources", cell: { kind: "count", value: (r) => r.source_count, tip: (r) => (r.source_count > 1 ? r.sources.map(folderOf).join("\n") : null) } },
    ],
  };
}

export function sourceTable(repo: string): TableSpec<SourceRow> {
  const one = (run: (row: SourceRow) => void | Promise<void>) => ([row]: readonly SourceRow[]) => row && run(row);
  const search = (row: SourceRow) => openTab(repo, "search", { source: row.source });
  const action = (id: string, icon: Action<SourceRow>["icon"], key: ReturnType<Action<SourceRow>["label"]>["key"], run: (row: SourceRow) => void | Promise<void>): Action<SourceRow> => ({ id, icon, label: () => ({ key }), run: one(run) });
  return {
    id: "churn-source", rowId: (r) => r.source, sort: { column: "bytes", descending: true }, select: "one", empty: "churn:empty", open: search,
    actions: [
      { ...action("top-folder", Info, "churn:actions.topFolder", (row) => openDetails({ repo, path: row.top_folder, folder: true, source: null })), applies: ([row]) => !!row?.top_folder },
      action("show-snapshots", ClockCounterClockwise, "dashboard:actions.showSnapshots", (row) => openTab(repo, "snapshots", { source: row.source })),
      action("show-in-tree", TreeStructure, "dashboard:actions.showInTree", (row) => openTab(repo, "tree", { source: row.source })),
      action("search-source", MagnifyingGlass, "churn:actions.searchSource", search),
      action("simulate-source", Flask, "dashboard:actions.simulate", (row) => simulateSource(repo, row.source)),
      null,
      action("copy-source", Copy, "dashboard:actions.copySource", (row) => copyText(row.source)),
    ],
    columns: [
      { id: "source", title: "churn:columns.source", card: "title", grows: true, min: 13, max: 50, raw: (r) => r.source, cell: { kind: "path", value: (r) => r.name }, sort: { by: "value", key: (r) => folderKey(r.source) } },
      ...figures<SourceRow>(),
      { id: "physical_all", title: "churn:columns.stored", tip: "churn:tips.stored", min: 6, cell: { kind: "size", value: (r) => r.physical_all ?? NOTHING } },
      { id: "top_folder", title: "churn:columns.topFolder", min: 11, max: 22, raw: (r) => r.top_folder, sort: false,
        cell: { kind: "text", value: (r) => (r.top_folder ? `${r.top_folder} (${format.size(r.top_folder_bytes)})` : NOTHING), tip: (r) => r.top_folder } },
    ],
  };
}

export function typeTable(repo: string): TableSpec<TypeRow> {
  const search = (row: TypeRow | undefined) => { if (row?.ext) openTab(repo, "search", { ext: row.ext }); };
  return {
    id: "churn-ext", rowId: (r) => r.ext, sort: { column: "bytes", descending: true }, select: "one", empty: "churn:empty", open: search,
    actions: [{ id: "search-ext", icon: MagnifyingGlass, label: () => ({ key: "churn:actions.searchType" }), applies: ([row]) => !!row?.ext, run: ([row]) => search(row) }],
    columns: [
      { id: "ext", title: "churn:columns.type", card: "title", grows: true, min: 10, max: 200, cell: { kind: "text", value: (r) => r.ext || say({ key: "churn:noType" }) } },
      ...figures<TypeRow>(),
    ],
  };
}
