import { filesText } from "@/format/amounts";
import { ArrowClockwise, ArrowSquareOut } from "@phosphor-icons/react";
import { type Action, actionFor } from "@/actions/action";
import { exclude, excludeDelete, prune, remove, restore } from "@/actions/changes";
import { details, download, inSearch, inSnapshots, inTree, itemCopies, itsFiles, mount, openDetails } from "@/actions/files";
import type { Item } from "@/actions/holders";
import { openThing } from "@/address/panel";
import { openTab } from "@/address/view";
import { folderKey } from "@/data/owners";
import { shortNameNow } from "@/data/repoNames";
import * as format from "@/format/format";
import { say } from "@/text/text";
import { type Column, FAILED, later, NOTHING, type Pill, type TableSpec } from "@/ui/table/columns";
import { copiesAdd } from "@/ui/table/withCopies";
import type { FolderMode, OldVersion } from "./data";
import { againFor, type FolderRow, type SearchRow } from "./rows";

const itemOf = (row: { item: Item }): Item => row.item;
/** A folder that was found is deleted, excluded and pruned in every backup that has it, not only the one named in its row. */
const everywhere = (action: Action<Item>): Action<Item> => actionFor<Item, Item>(action, (item) => (item.folder ? { ...item, source: null } : item));
const files = (count: number) => say({ key: "files:count", values: { count, shown: format.count(count) } });

/** A file of another repository opens there. */
function openElsewhere({ repo, path, source }: Item): void {
  openTab(repo, "search");
  openThing({ kind: "file", path, source });
}
const elsewhere: Action<SearchRow> = {
  id: "open-there", icon: ArrowSquareOut, applies: (rows) => rows.length === 1 && !!rows[0]?.elsewhere,
  label: ([row]) => ({ key: "search:openIn", values: { repo: row ? shortNameNow(row.item.repo) : "" } }), run: ([row]) => { if (row) openElsewhere(row.item); },
};
/** Everything else is for the open repository. */
const here = (action: Action<Item>): Action<SearchRow> => {
  const own = actionFor<SearchRow, Item>(action, itemOf);
  return { ...own, applies: (rows) => rows.every((r) => !r.elsewhere) && own.applies?.(rows) !== false };
};

/** For a folder whose figures couldn't be worked out. */
const again = <Row extends { item: Item; loose: boolean }>(failed: (row: Row) => boolean): Action<Row> => ({
  id: "work-out-again", icon: ArrowClockwise, label: () => ({ key: "search:folders.again" }), applies: ([row, ...others]) => !!row && !others.length && row.item.folder && failed(row),
  run: ([row]) => { if (row) againFor(row.item.repo, { path: row.item.path, loose: row.loose }); },
});

/** "own files": the row leaves out the subfolders, which is worth saying where the others don't. */
const ownFiles = (mode: FolderMode) => ({ loose }: { loose: boolean }): Pill | null => (loose && mode !== "own"
  ? { label: say({ key: "search:ownFiles" }), tone: "neutral", tip: say({ key: "search:ownFilesTip" }) } : null);
const heldBy = (count: number) => (count > 1 ? say({ key: "search:heldBy", values: { count } }) : null);
const warnAbove1 = (count: number) => (count > 1 ? "warn" as const : undefined);

function onDisk({ item, files: all, deleted }: SearchRow): Pill {
  if (!deleted) return { label: say({ key: "search:onDisk.yes" }), tone: "neutral" };
  if (!item.folder || deleted >= all) return { label: say({ key: "search:onDisk.deleted" }), tone: "danger" };
  return { label: say({ key: "search:onDisk.some", values: { count: deleted, shown: format.count(deleted) } }), tone: "warn" };
}

/** Files, or files and folders in one list. Every order comes from the server, over all pages. */
export function filesTable(everyRepo: boolean, mode: FolderMode): TableSpec<SearchRow> {
  const by = (name: string) => ({ by: "server" as const, name });
  const columns: Column<SearchRow>[] = [
    ...(everyRepo ? [{ id: "repo", title: "search:columns.repo" as const, sort: false as const, cell: { kind: "text" as const, value: (r: SearchRow) => r.repoName } }] : []),
    { id: "full_path", title: "search:columns.path", card: "title", grows: true, min: 26, max: 70, sort: by("full_path"),
      cell: { kind: "name", value: (r) => r.item.path, folder: (r) => r.item.folder, pill: ownFiles(mode), note: (r) => (r.item.folder ? files(r.files) : r.owner) } },
    { id: "size", title: "search:columns.size", tip: "search:tips.size", card: "value", min: 5.5, sort: by("size"), cell: { kind: "size", value: (r) => r.size } },
    { id: "physical", title: "search:columns.physical", tip: "search:tips.physical", min: 5.5, sort: by("physical"), cell: { kind: "size", value: (r) => later(r.physical) } },
    { id: "sources", title: "search:columns.sources", tip: "search:tips.sources", sort: false, cell: { kind: "count", value: (r) => r.sources || 1, tone: (r) => warnAbove1(r.sources), tip: (r) => heldBy(r.sources) } },
    { id: "stored", title: "search:columns.physicalAll", tip: "search:tips.physicalAll", min: 5.5, sort: by("stored"), cell: { kind: "size", value: (r) => later(r.stored) } },
    { id: "frees", title: "search:columns.reclaimable", tip: "search:tips.reclaimableAll", min: 5.5, sort: by("frees"), cell: { kind: "size", value: (r) => later(r.frees), before: (r) => copiesAdd(r.frees, r.withCopies) } },
    { id: "ext", title: "search:columns.ext", max: 7, sort: by("ext"), cell: { kind: "text", value: (r) => (r.item.folder ? say({ key: "search:folder" }) : r.ext || NOTHING), tone: (r) => (r.item.folder ? "neutral" : undefined) } },
    { id: "versions", title: "search:columns.versions", sort: by("versions"), cell: { kind: "count", value: (r) => later(r.versions) } },
    { id: "copies", title: "search:columns.copies", tip: "search:tips.copies", sort: false,
      cell: { kind: "count", value: (r) => r.copies, tone: (r) => (typeof r.copies === "number" ? warnAbove1(r.copies) : undefined), tip: (r) => (typeof r.copies === "number" && r.copies > 1 ? say({ key: "search:sameContentAt", values: { count: r.copies } }) : null) } },
    { id: "last_seen", title: "search:columns.lastSeen", card: "note", sort: by("last_seen"), cell: { kind: "time", value: (r) => r.lastSeen } },
    { id: "first_seen", title: "search:columns.firstSeen", sort: by("first_seen"), cell: { kind: "time", value: (r) => r.firstSeen } },
    { id: "in_latest", title: "search:columns.onDisk", sort: by("in_latest"), cell: { kind: "text", value: (r) => onDisk(r).label, tone: (r) => { const { tone } = onDisk(r); return tone === "neutral" ? undefined : tone; } } },
    { id: "source", title: "search:columns.source", max: 18, sort: by("source"),
      cell: { kind: "text", value: (r) => r.sourceName ?? say({ key: "search:sourceCount", values: { count: r.sources } }), tone: (r) => (r.sourceName === null ? "neutral" : undefined) } },
  ];
  return {
    id: everyRepo ? "search-all" : "search",
    rowId: (row) => row.id,
    sort: { column: "stored", descending: true },
    order: "given",
    select: everyRepo ? "one" : "many",
    empty: "search:none",
    open: ({ item, elsewhere: away }) => (away ? openElsewhere(item) : void openDetails(item)),
    actions: [elsewhere, here(details), here(itsFiles), again<SearchRow>((r) => r.frees === FAILED), here(inTree), here(inSnapshots), null, here(everywhere(restore)), here(download), here(mount), here(everywhere(exclude)), here(everywhere(prune)), null, here(everywhere(remove)), here(everywhere(excludeDelete))],
    copy: itemCopies(itemOf),
    columns,
  };
}

/** Folders ranked by the space they take, to find the biggest. */
export const foldersTable = (mode: FolderMode): TableSpec<FolderRow> => ({
  id: "search-folders",
  rowId: (row) => row.id,
  sort: { column: "physical", descending: true },
  select: "many",
  empty: "search:noFolders",
  open: ({ item }) => void openDetails(item),
  actions: [actionFor(details, itemOf), actionFor(itsFiles, itemOf), again<FolderRow>((r) => r.reclaimable === FAILED), ...[null, everywhere(restore), everywhere(exclude), everywhere(prune), null, everywhere(remove), everywhere(excludeDelete)].map((a) => a && actionFor<FolderRow, Item>(a, itemOf))],
  copy: itemCopies(itemOf),
  columns: [
    { id: "repo", title: "search:columns.repo", optional: true, sort: false, cell: { kind: "text", value: (r) => r.repoName } },
    { id: "folder", title: "search:columns.folder", card: "title", grows: true, min: 18, max: 70, cell: { kind: "name", value: (r) => r.item.path, folder: () => true, pill: ownFiles(mode) } },
    { id: "physical", title: "search:columns.physical", tip: "search:tips.physical", card: "value", min: 5.5, sort: { by: "value", key: (r) => r.rank }, cell: { kind: "size", value: (r) => later(r.physical) } },
    { id: "physical_all", title: "search:columns.physicalAll", tip: "search:tips.physicalAllShown", min: 5.5, cell: { kind: "size", value: (r) => later(r.physicalAll) } },
    { id: "logical", title: "search:columns.size", tip: "search:tips.size", min: 5.5, cell: { kind: "size", value: (r) => r.size } },
    { id: "sources", title: "search:columns.sources", tip: "search:tips.folderSources", cell: { kind: "count", value: (r) => r.sources || 1, tone: (r) => warnAbove1(r.sources), tip: (r) => heldBy(r.sources) } },
    { id: "files", title: "search:columns.files", card: "note", cardText: (r) => filesText(r.files), cell: { kind: "count", value: (r) => r.files } },
    { id: "folder_versions", title: "search:columns.versions", tip: "search:tips.folderVersions", cell: { kind: "count", value: (r) => later(r.versions) } },
    { id: "deleted_files", title: "search:columns.deleted", cell: { kind: "count", value: (r) => r.deleted } },
    { id: "deleted_pct", title: "search:columns.deletedShare", cell: { kind: "percent", digits: 0, value: (r) => (r.files ? (r.deleted / r.files) * 100 : null) } },
    { id: "avg_size", title: "search:columns.average", min: 5.5, cell: { kind: "size", value: (r) => (!r.files ? null : typeof r.physical === "number" ? Math.round(r.physical / r.files) : later(r.physical)) } },
    { id: "reclaim_val", title: "search:columns.reclaimable", tip: "search:tips.reclaimableShown", min: 5.5, cell: { kind: "size", value: (r) => later(r.reclaimable), before: (r) => copiesAdd(r.reclaimable, r.withCopies), tone: () => "ok" } },
    { id: "last_seen", title: "search:columns.lastSeen", card: "note", cell: { kind: "time", value: (r) => r.lastSeen } },
  ],
});

/** One old version of a file, which frees this much by itself. */
export interface OldRow extends OldVersion {
  item: Item;
  sourceName: string;
}

const pruneOld: Action<Item> = { ...prune, label: () => ({ key: "search:old.prune" }) };

export const oldVersionsTable: TableSpec<OldRow> = {
  id: "old-versions",
  rowId: (row) => `${row.source}|${row.full_path}|${row.first}`,
  sort: { column: "frees", descending: true },
  select: "one",
  empty: "search:old.none",
  open: ({ item }) => void openDetails(item),
  actions: [details, inSearch, null, pruneOld].map((a) => a && actionFor(a, itemOf)),
  copy: { path: (r) => r.full_path, source: (r) => r.source },
  columns: [
    { id: "full_path", title: "search:columns.file", card: "title", grows: true, min: 16, max: 70, cell: { kind: "name", value: (r) => r.full_path, folder: () => false } },
    { id: "source", title: "search:columns.source", max: 22, sort: { by: "value", key: (r) => folderKey(r.source) }, cell: { kind: "text", value: (r) => r.sourceName } },
    { id: "first", title: "search:columns.versionFrom", card: "note", cell: { kind: "time", day: true, value: (r) => r.first } },
    { id: "size", title: "search:columns.logical", tip: "search:tips.logical", min: 5.5, cell: { kind: "size", value: (r) => r.size } },
    { id: "frees", title: "search:columns.reclaimable", tip: "search:tips.reclaimableOwn", card: "value", min: 5.5, cell: { kind: "size", value: (r) => later(r.frees), tone: () => "ok", strong: true } },
    { id: "versions", title: "search:columns.versions", tip: "search:tips.fileVersions", cell: { kind: "count", value: (r) => later(r.versions) } },
    { id: "prune", title: "search:columns.actions", align: "center", cell: { kind: "actions", actions: [actionFor({ ...prune, label: () => ({ key: "search:old.pruneShort" }) }, itemOf)] } },
  ],
};
