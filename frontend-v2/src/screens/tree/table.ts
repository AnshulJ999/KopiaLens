import { filesText } from "@/format/amounts";
import { FolderOpen } from "@phosphor-icons/react";
import { type Action, actionFor } from "@/actions/action";
import { deleteItems, exclude, excludeDelete, prune, remove, restore } from "@/actions/changes";
import { details, download, inSearch, itemCopies, mount, openDetails } from "@/actions/files";
import type { Item } from "@/actions/holders";
import { viewNow } from "@/address/views";
import { extensionOf } from "@/format/paths";
import { showSelection } from "@/panels/selection/Selection";
import { later, NOTHING, type TableSpec } from "@/ui/table/columns";
import { copiesAdd } from "@/ui/table/withCopies";
import { openFolder, toggleFolder } from "./data";
import type { TreeRow } from "./rows";

const itemOf = (row: TreeRow): Item => row.item;
const open: Action<Item> = {
  id: "open", icon: FolderOpen, label: () => ({ key: "tree:open" }), applies: (items) => items.length === 1 && !!items[0]?.folder,
  run: ([item]) => { if (item) openFolder(item.repo, item.path); },
};

/** What the tree's filters hide is not part of what is deleted from it. */
const filtersOf = (repo: string) => { const { deleted, big, ext } = viewNow(repo, "tree"); return { deleted_only: !!deleted, over_gb: big ? 1 : 0, ext: ext ? String(ext) : null }; };
const seen: Action<Item> = { ...details, run: (items) => (items.length > 1 ? showSelection(items, filtersOf(items[0]?.repo ?? "")) : details.run(items)) };
const removeSeen: Action<Item> = { ...remove, run: (items) => deleteItems(items, filtersOf(items[0]?.repo ?? "")) };

export const treeTable: TableSpec<TreeRow> = {
  id: "tree",
  rowId: (row) => row.id,
  sort: { column: "size", descending: true },
  order: "given",
  select: "many",
  plain: (row) => row.plain,
  open: ({ item }) => { if (item.folder) openFolder(item.repo, item.path); else void openDetails(item); },
  empty: "tree:empty",
  actions: [open, seen, inSearch, null, restore, download, mount, exclude, prune, null, removeSeen, excludeDelete].map((a) => a && actionFor(a, itemOf)),
  copy: itemCopies(itemOf),
  columns: [
    { id: "name", title: "tree:columns.name", card: "title", grows: true, min: 16, max: 60,
      cell: { kind: "name", value: (r) => r.name, folder: (r) => r.item.folder, level: (r) => r.level, branch: (r) => r.branch, toggle: (r) => toggleFolder(r.tree, r.item.path) } },
    { id: "size", title: "tree:columns.size", tip: "tree:tips.size", card: "value", min: 5.5, cell: { kind: "size", value: (r) => r.size } },
    { id: "physical", title: "tree:columns.physical", tip: "tree:tips.physical", min: 5.5, cell: { kind: "size", value: (r) => r.physical } },
    { id: "physical_all", title: "tree:columns.physicalAll", tip: "tree:tips.physicalAll", sort: false, min: 5.5, cell: { kind: "size", value: (r) => later(r.physicalAll) } },
    { id: "reclaim", title: "tree:columns.reclaimable", tip: "tree:tips.reclaimable", sort: false, min: 5.5, cell: { kind: "size", value: (r) => later(r.reclaimable), before: (r) => copiesAdd(r.reclaimable, r.withCopies), tone: () => "ok" } },
    { id: "pct", title: "tree:columns.share", tip: "tree:tips.share", cell: { kind: "bar", value: (r) => r.share } },
    { id: "files", title: "tree:columns.files", card: "note", cardText: (r) => filesText(r.files), cell: { kind: "count", value: (r) => r.files } },
    { id: "versions", title: "tree:columns.versions", tip: "tree:tips.versions", cell: { kind: "count", value: (r) => later(r.versions) } },
    { id: "modified", title: "tree:columns.modified", card: "note", cell: { kind: "time", value: (r) => r.modified } },
    { id: "last_seen", title: "tree:columns.lastSeen", tip: "tree:tips.lastSeen", cell: { kind: "time", value: (r) => r.lastSeen } },
    { id: "ext", title: "tree:columns.ext", optional: true, cell: { kind: "text", value: (r) => (r.item.folder ? NOTHING : extensionOf(r.name) || NOTHING) } },
    { id: "src_count", title: "tree:columns.sources", tip: "tree:tips.sources", optional: true, sort: false,
      cell: { kind: "count", value: (r) => later(r.sources), tone: (r) => (typeof r.sources === "number" && r.sources > 1 ? "warn" : undefined) } },
    { id: "type", title: "tree:columns.type", optional: true, cell: { kind: "text", value: (r) => (r.item.folder ? "folder" : "file") } },
  ],
};
