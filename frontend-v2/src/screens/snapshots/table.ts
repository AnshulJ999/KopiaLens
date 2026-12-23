import { ArrowsLeftRight, CheckSquare, ClockCounterClockwise, Copy, CopySimple, FolderOpen, PencilSimple, PushPin, PushPinSlash, Tag, Trash, TreeStructure } from "@phosphor-icons/react";
import { type Action, actionFor } from "@/actions/action";
import { restoreItems } from "@/actions/changes";
import { mount } from "@/actions/files";
import type { Item } from "@/actions/holders";
import { describeSnapshot, type PickedSnapshot, pinsOf, pinSnapshots, renamePin, unpinSnapshots } from "@/actions/snapshots";
import { openTab } from "@/address/view";
import { queryClient } from "@/data/client";
import { indexStatusQuery } from "@/data/indexStatus";
import { EVERY_SOURCE, folderKey, folderOf, ownerOf } from "@/data/owners";
import { snapshotListQuery } from "@/data/snapshots";
import { filesText } from "@/format/amounts";
import * as format from "@/format/format";
import { pinPill, type RetentionChips, retentionPill } from "@/look/retention";
import { showBrowse } from "@/panels/snapshots/Browse";
import { showCompare } from "@/panels/snapshots/Compare";
import { showDeleteSnapshots } from "@/panels/snapshots/DeleteSnapshots";
import { say } from "@/text/text";
import { copyText } from "@/ui/copy";
import { type Column, NOTHING, type TableSpec } from "@/ui/table/columns";
import { pickDuplicates, pickUnretained } from "./pick";

type Row = PickedSnapshot;

const itemOf = ({ repo, source, id }: Row): Item => ({ repo, source, snapshot: id, path: folderOf(source), folder: true });
const one = (run: (row: Row) => void | Promise<void>) => ([row]: readonly Row[]) => row && run(row);
const single = (rows: readonly Row[]) => rows.length === 1;
const timeOf = (row: Row) => format.toDate(row.start_time).getTime();

/** Opens a snapshot's files: in Tree, or in a window of its own where there is no index to build Tree from. */
function openSnapshot(row: Row, hasTree: boolean): void {
  if (hasTree && !queryClient.getQueryData(indexStatusQuery(row.repo).queryKey)?.never_indexed) openTab(row.repo, "tree", { source: row.source, snapshot: row.id, mode: "full" });
  else showBrowse(row);
}

interface About {
  repo: string;
  /** One source, or EVERY_SOURCE: each row then says which one it is of. */
  source: string;
  /** Only this computer's backups show; null shows everyone's. */
  owner: string | null;
  /** Reached through a kopia server: no index, so no space figures, and kopia changes nothing there. */
  server: boolean;
  demo: boolean;
  /** One card at a time, so there is nothing to pick several rows with. */
  phone: boolean;
  chips: RetentionChips;
}

export function snapshotsTable({ repo, source: of, owner, server, demo, phone, chips }: About): TableSpec<Row> {
  const every = of === EVERY_SOURCE;
  const listed = () => (queryClient.getQueryData(snapshotListQuery(repo, of).queryKey)?.snapshots ?? []).filter((r) => !every || owner === null || ownerOf(r.source) === owner);
  const open: Action<Row> = {
    id: "show-in-tree", icon: server ? FolderOpen : TreeStructure, label: () => ({ key: server ? "snapshots:actions.browse" : "files:showInTree" }), applies: single, run: one((row) => openSnapshot(row, !server)),
  };
  const restore: Action<Row> = {
    id: "restore", icon: ClockCounterClockwise, label: () => ({ key: "snapshots:actions.restore" }), applies: single, run: one((row) => restoreItems([itemOf(row)])),
  };
  const describe: Action<Row> = {
    id: "edit-description", icon: PencilSimple, needs: "non_destructive", label: () => ({ key: "snapshots:actions.describe" }), applies: (rows) => single(rows) && !server && !demo, run: one(describeSnapshot),
  };
  const compare: Action<Row> = {
    id: "compare", icon: ArrowsLeftRight, label: () => ({ key: "snapshots:actions.compare" }), applies: (rows) => rows.length === 2, run: (rows) => showCompare(rows),
  };
  const pin: Action<Row> = { id: "pin", icon: PushPin, needs: "non_destructive", label: (rows) => ({ key: "snapshots:actions.pin", values: { count: rows.length } }), run: pinSnapshots };
  const named = (key: "snapshots:actions.pinName" | "snapshots:actions.pinNameAsk") => (rows: readonly Row[]) =>
    (pinsOf(rows).length > 1 ? pinsOf(rows).map((name) => ({ id: name, label: { key, values: { name } } })) : []);
  const unpin: Action<Row> = {
    id: "unpin", icon: PushPinSlash, needs: "non_destructive", label: (rows) => ({ key: "snapshots:actions.unpin", values: { count: rows.length } }), applies: (rows) => pinsOf(rows).length > 0, choices: named("snapshots:actions.pinName"),
    run: (rows, name = pinsOf(rows)[0]) => { if (name !== undefined) return unpinSnapshots(rows, name); },
  };
  const rename: Action<Row> = {
    id: "rename-pin", icon: Tag, needs: "non_destructive", label: () => ({ key: "snapshots:actions.renamePin" }), applies: (rows) => pinsOf(rows).length > 0, choices: named("snapshots:actions.pinNameAsk"),
    run: (rows, name = pinsOf(rows)[0]) => { if (name !== undefined) return renamePin(rows, name); },
  };
  const unretained: Action<Row> = { id: "select-unretained", icon: CheckSquare, label: () => ({ key: "snapshots:actions.selectUnretained" }), applies: () => !server && !phone, run: () => pickUnretained(repo, listed()) };
  const duplicates: Action<Row> = { id: "select-duplicates", icon: CopySimple, label: () => ({ key: "snapshots:actions.selectDuplicates" }), applies: () => !server && !phone, run: () => pickDuplicates(repo, listed()) };
  const remove: Action<Row> = {
    id: "delete-snapshots", icon: Trash, danger: true, label: (rows) => ({ key: "snapshots:actions.delete", values: { count: rows.length } }), applies: () => !server, run: showDeleteSnapshots,
  };
  const copyId: Action<Row> = {
    id: "copy-id", icon: Copy, label: (rows) => ({ key: "snapshots:actions.copyId", values: { count: rows.length } }), run: (rows) => copyText(rows.map((r) => r.id).join("\n")),
  };

  const source: Column<Row> = {
    id: "source", title: "snapshots:columns.source", card: "title", grows: true, min: 12, max: 44, raw: (r) => r.source, cell: { kind: "path", value: (r) => r.sourceName }, sort: { by: "value", key: (r) => folderKey(r.source) },
  };
  const space: Column<Row>[] = [
    { id: "physical", title: "snapshots:columns.physical", min: 5.5, cell: { kind: "size", value: (r) => r.physical } },
    { id: "accum", title: "snapshots:columns.accum", cell: { kind: "ratio", digits: 2, value: (r) => r.accum } },
    { id: "churn", title: "snapshots:columns.churn", min: 5.5, cell: { kind: "size", value: (r) => r.churn } },
    { id: "reclaimable", title: "snapshots:columns.reclaimable", tip: "snapshots:tips.reclaimable", card: "note", min: 5.5, cell: { kind: "size", value: (r) => r.reclaimable },
      cardText: (r) => (r.reclaimable === null ? "" : say({ key: "snapshots:card.reclaimable", values: { size: format.size(r.reclaimable) } })) },
  ];
  return {
    // Its columns and usual order are others for one source than for all of them, so each keeps a layout of its own.
    id: every ? "snapshots-all" : "snapshots",
    rowId: (r) => r.id,
    sort: { column: every && !server ? "reclaimable" : "start_time", descending: true },
    select: "many",
    open: (row) => openSnapshot(row, !server),
    empty: "snapshots:empty",
    actions: [open, restore, actionFor(mount, itemOf), describe, null, compare, pin, unpin, rename, null, unretained, duplicates, null, remove, null, copyId],
    columns: [
      ...(every ? [source] : []),
      { id: "start_time", title: "snapshots:columns.time", card: every ? "note" : "title", cell: { kind: "time", value: (r) => r.start_time } },
      { id: "age", title: "snapshots:columns.age", optional: true, cell: { kind: "time", as: "relative", value: (r) => r.start_time }, sort: { by: "value", key: (r) => -timeOf(r) } },
      { id: "description", title: "snapshots:columns.description", card: "note", cardText: (r) => r.description, min: 7, max: 24, cell: { kind: "text", value: (r) => r.description || NOTHING } },
      { id: "logical", title: "snapshots:columns.logical", card: "value", min: 5.5, cell: { kind: "size", value: (r) => r.logical } },
      ...(server ? [] : space),
      { id: "files", title: "snapshots:columns.files", card: "note", cardText: (r) => filesText(r.files), cell: { kind: "count", value: (r) => r.files } },
      { id: "dirs", title: "snapshots:columns.dirs", cell: { kind: "count", value: (r) => r.dirs } },
      { id: "retention", title: "snapshots:columns.retention", grows: !every, min: 9, max: every ? 12 : 60, cell: { kind: "pills", value: (r) => r.retention.map((rule) => retentionPill(rule, chips)) } },
      { id: "pins", title: "snapshots:columns.pins", card: "note", cardText: (r) => r.pins?.join(", "), min: 5.5, max: every ? 8 : 24, cell: { kind: "pills", value: (r) => (r.pins ?? []).map(pinPill) } },
      { id: "id", title: "snapshots:columns.id", max: every ? 11 : 17, cell: { kind: "text", value: (r) => r.id } },
    ],
  };
}
