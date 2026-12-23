import { MagnifyingGlass, TreeStructure } from "@phosphor-icons/react";
import type { Action } from "@/actions/action";
import { driveLabel, driveOrder, driveRoot, type Volumes } from "@/data/backblaze";
import * as format from "@/format/format";
import { say } from "@/text/text";
import type { Column, TableSpec, Tone } from "@/ui/table/columns";
import { filesText } from "./parts";
import { showInSearch, showInTree } from "./places";
import type { DriveTotals } from "./queries";

type Counted = Pick<DriveTotals, "drive" | "backed_files" | "auth_files" | "diff" | "queue_files">;

/** The difference to Backblaze's own count matters only when files still in its queue don't explain it. */
const waiting = ({ diff, queue_files }: Counted) => !!diff && diff > 0 && diff <= queue_files;
const diffTone = (row: Counted): Tone => (row.diff === 0 ? "ok" : waiting(row) ? "neutral" : "danger");
const diffTip = (row: Counted): string => say(row.diff === 0 ? { key: "backblaze:diff.same" }
  : waiting(row) ? { key: row.queue_files === 1 ? "backblaze:diff.waiting_one" : "backblaze:diff.waiting_other", values: { n: format.count(row.queue_files) } }
    : { key: "backblaze:diff.differs" });

export const driveColumn = <Row extends { drive: string }>(v: Volumes): Column<Row> => ({
  id: "drive", title: "backblaze:columns.drive", min: 4.5,
  cell: { kind: "text", value: (r) => driveLabel(v, r.drive) }, sort: { by: "value", key: (r) => driveOrder(v, r.drive) },
});

const backed: Column<Counted> = { id: "backed_files", title: "backblaze:columns.backedFiles", card: "value", cardText: (r) => filesText(r.backed_files), cell: { kind: "count", value: (r) => r.backed_files } };
const compared: Column<Counted>[] = [
  { id: "auth_files", title: "backblaze:columns.authoritative", tip: "backblaze:tips.authoritative", cell: { kind: "count", value: (r) => r.auth_files } },
  { id: "diff", title: "backblaze:columns.diff", tip: "backblaze:tips.diff", card: "note", cardText: (r) => (r.auth_files === null ? "" : diffTip(r)), cell: { kind: "count", value: (r) => r.diff, signed: "+0", tone: diffTone, tip: diffTip } },
];

export function drivesTable(repo: string, v: Volumes): TableSpec<DriveTotals> {
  const browse: Action<DriveTotals> = {
    id: "browse-drive", icon: TreeStructure, label: () => ({ key: "backblaze:actions.browseDrive" }), run: ([row]) => { if (row) showInTree(repo, v, driveRoot(v, row.drive)); },
  };
  const search: Action<DriveTotals> = {
    id: "search-drive", icon: MagnifyingGlass, label: () => ({ key: "backblaze:actions.searchDrive" }), run: ([row]) => { if (row) showInSearch(repo, "", { drive: row.drive }); },
  };
  return {
    id: "bz-dashboard", rowId: (r) => r.drive, sort: { column: "drive", descending: false }, select: "one", empty: "backblaze:empty",
    open: (row) => showInTree(repo, v, driveRoot(v, row.drive)),
    actions: [browse, search],
    columns: [
      { ...driveColumn(v), card: "title" }, backed,
      { id: "backed_bytes", title: "backblaze:columns.backedSize", card: "note", cell: { kind: "size", value: (r) => r.backed_bytes } },
      { id: "excluded_files", title: "backblaze:columns.excludedFiles", cell: { kind: "count", value: (r) => r.excluded_files } },
      { id: "excluded_bytes", title: "backblaze:columns.excludedSize", cell: { kind: "size", value: (r) => r.excluded_bytes } },
      { id: "total", title: "backblaze:columns.scanned", tip: "backblaze:tips.scanned", cell: { kind: "count", value: (r) => r.total } },
      ...compared,
    ],
  };
}

/** The same drives with only what Health is about: whether the two counts agree. */
export const countsTable = (v: Volumes): TableSpec<DriveTotals> => ({
  id: "bz-health", rowId: (r) => r.drive, sort: { column: "drive", descending: false }, select: "one", empty: "backblaze:empty", actions: [],
  columns: [{ ...driveColumn(v), card: "title" }, backed, ...compared],
});
