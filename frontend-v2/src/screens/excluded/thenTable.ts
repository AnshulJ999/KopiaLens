import { ArrowUUpLeft, FolderOpen } from "@phosphor-icons/react";
import type { Action } from "@/actions/action";
import * as format from "@/format/format";
import { say } from "@/text/text";
import { NOTHING, type Pill, type TableSpec, type Tone } from "@/ui/table/columns";
import { openLocation } from "./data";
import type { Differences, FolderThen } from "./days";
import { join } from "./table";

type Change = Differences["items"][number];
type Later = "same" | "changed" | "gone" | "new" | "repository" | "pending";

/** A file or folder as it was, and what became of it. */
export interface Then {
  path: string;
  name: string;
  folder: boolean;
  later: Later;
  /** What came of it, and how many bytes that is about. */
  since: string;
  weight: number;
  /** `null`: it wasn't there yet, or nobody knows. */
  size: number | null;
  files: number | null;
  modified: number | null;
  /** Of an earlier day only its size and count are known. */
  hasNames: boolean;
}

/** The state of a folder that is a kopia repository: a list says how many files it has, but not of an earlier day. */
const REPOSITORY = 4;

function sinceOf({ is_dir: isFolder, sum: { came, went, changed, unnamed }, before, after }: Change): string {
  if (!isFolder && before && after) return say({ key: "excluded:then.sizes", values: { before: format.size(before.bytes), after: format.size(after.bytes) } });
  const part = (key: "new" | "changed" | "deleted" | "more" | "less", [files, bytes]: readonly [number, number]) => (files || bytes ? [say({ key: `excluded:then.${key}`, values: { size: format.size(Math.abs(bytes)) } })] : []);
  return [...part("new", came), ...part("changed", changed), ...part("deleted", went), ...part(unnamed[1] < 0 ? "less" : "more", unnamed)].join(" · ");
}
const weightOf = ({ sum: { came, went, changed, unnamed } }: Change): number => came[1] + went[1] + changed[1] + Math.abs(unnamed[1]);

/** What was there on that day, with what became of it. `onlyChanged`: only where something did, and what has come since. */
export function thenRows(folder: string, then: FolderThen | undefined, differences: Differences | undefined, onlyChanged: boolean): Then[] {
  const changes = new Map(differences?.items.map((c) => [`${c.is_dir}/${c.name}`, c]));
  const rows = (then?.items ?? []).map((i): Then => {
    const change = changes.get(`${i.is_dir}/${i.name}`);
    const isRepository = i.state === REPOSITORY || !!change?.is_unknown;
    return {
      path: join(folder, i.name), name: i.name, folder: i.is_dir, hasNames: i.names_kept, modified: i.changed || null, size: isRepository ? null : i.bytes, files: isRepository ? null : i.files,
      later: change && !change.is ? "gone" : isRepository ? "repository" : !differences ? "pending" : change ? "changed" : "same", since: change ? sinceOf(change) : "", weight: change ? weightOf(change) : 0,
    };
  });
  if (!onlyChanged) return rows;
  const came = (differences?.items ?? []).filter((c) => !c.was).map((c): Then => ({
    path: join(folder, c.name), name: c.name, folder: c.is_dir, hasNames: true, modified: null, size: null, files: null, later: "new", since: sinceOf(c), weight: weightOf(c),
  }));
  return [...rows.filter((r) => r.later === "changed" || r.later === "gone"), ...came];
}

const TONE: Record<Later, Tone> = { same: "neutral", changed: "accent", gone: "danger", new: "ok", repository: "neutral", pending: "neutral" };

/** `comparing`: with another day rather than with now. */
export function thenTable({ repo, drive, comparing }: { repo: string; drive: string; comparing: boolean }): TableSpec<Then> {
  const open: Action<Then> = { id: "open", icon: FolderOpen, label: () => ({ key: "tree:open" }), applies: ([row]) => !!row?.folder && row.later !== "new", run: ([row]) => row && openLocation(repo, row.path, drive, true) };
  const now: Action<Then> = { id: "now", icon: ArrowUUpLeft, label: () => ({ key: "excluded:then.showNow" }), applies: ([row]) => !!row?.folder && row.later !== "gone", run: ([row]) => row && openLocation(repo, row.path, drive) };
  return {
    id: "excluded-then", rowId: (r) => r.path, sort: { column: "size", descending: true }, select: "one", empty: "excluded:empty",
    open: (row) => { if (row.folder) openLocation(repo, row.path, drive, row.later !== "new"); },
    actions: [open, now],
    copy: { path: (r) => r.path },
    columns: [
      { id: "name", title: "excluded:columns.name", card: "title", grows: true, min: 15, max: 70, cell: { kind: "name", value: (r) => r.name, folder: (r) => r.folder, note: (r) => (r.hasNames ? null : say({ key: "excluded:then.onlySum" })) } },
      { id: "later", title: comparing ? "excluded:then.columns.later" : "excluded:then.columns.now", tip: comparing ? "excluded:then.tips.later" : "excluded:then.tips.now", card: "note", min: 7, sort: { by: "value", key: (r) => r.later },
        cell: { kind: "pills", value: (r) => (r.later === "pending" ? NOTHING : [{ label: say({ key: `excluded:then.state.${r.later}` }), tone: TONE[r.later] } satisfies Pill]) } },
      { id: "since", title: "excluded:then.columns.since", tip: "excluded:then.tips.since", min: 18, max: 30, sort: { by: "value", key: (r) => r.weight }, cell: { kind: "text", value: (r) => r.since || NOTHING } },
      { id: "size", title: "excluded:then.columns.size", tip: "excluded:then.tips.size", card: "value", min: 5.5, cell: { kind: "size", value: (r) => r.size ?? NOTHING } },
      { id: "files", title: "excluded:columns.files", cell: { kind: "count", value: (r) => (r.folder ? r.files ?? NOTHING : NOTHING) } },
      { id: "modified", title: "excluded:columns.modified", tip: "excluded:then.tips.modified", cell: { kind: "time", value: (r) => r.modified ?? NOTHING } },
    ],
  };
}
