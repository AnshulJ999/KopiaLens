import { Calculator, Copy, FolderOpen, Info, Prohibit, SlidersHorizontal, UploadSimple } from "@phosphor-icons/react";
import type { Action } from "@/actions/action";
import { separatorOf, withoutEnd } from "@/format/paths";
import * as format from "@/format/format";
import { showExclude } from "@/panels/exclude/Exclude";
import { showBackUp } from "@/panels/excluded/BackUp";
import { showExcludedDetails } from "@/panels/excluded/Details";
import { showPolicyFor } from "@/panels/policy/PolicyPanel";
import { say, type Text } from "@/text/text";
import { copyText } from "@/ui/copy";
import { type Column, NOTHING, type Pill, type TableSpec, type Tone } from "@/ui/table/columns";
import { type BackedUpAs, countSize, type Drive, type Entry, openLocation, type Shown } from "./data";

/** A drive, an added place, a folder or a file, and how much of it is in a backup. */
export interface Row {
  path: string;
  /** The same thing as the backups name it, which differs for a place that is backed up on another computer. */
  backupPath: string;
  name: string;
  folder: boolean;
  status: Entry["status"] | "drive";
  /** Why there is no size to show, where there isn't. */
  unknown: "counting" | "not_counted" | "other_disk" | "not_indexed" | null;
  used: number;
  as: BackedUpAs | null;
  total: number;
  backed: number;
  excluded: number;
  share: number | null;
  files: number;
  backedFiles: number;
  excludedFiles: number;
  lastBacked: string | null;
  repos: string;
  backblaze: number;
  modified: string | null;
}

const UNKNOWN = ["counting", "not_counted", "other_disk", "not_indexed"] as const;
const unknownOf = (state: string, counting = false): Row["unknown"] => (counting ? "counting" : UNKNOWN.find((u) => u === state) ?? null);
const join = (folder: string, name: string) => { const separator = separatorOf(folder); const start = withoutEnd(folder); return start.endsWith(separator) ? start + name : start + separator + name; };

export const driveRow = (d: Drive): Row => ({
  path: d.path, backupPath: d.backed_up_as?.path ?? d.path, name: withoutEnd(d.path), folder: true, status: "drive", unknown: unknownOf(d.state, d.counting), used: d.used, as: d.backed_up_as,
  total: d.total_size ?? 0, backed: d.backed_bytes, excluded: d.excluded_bytes, share: d.total_size ? (d.excluded_bytes / d.total_size) * 100 : null,
  files: d.total_files ?? 0, backedFiles: d.backed_files, excludedFiles: d.excluded_files, lastBacked: null, repos: "", backblaze: d.bz_backed_bytes, modified: null,
});
export const entryRow = (folder: string, as: BackedUpAs | null) => (e: Entry): Row => ({
  path: join(folder, e.name), backupPath: join(as?.path ?? folder, e.name), name: e.name, folder: e.is_dir, status: e.status, unknown: unknownOf(e.status), used: 0, as: null,
  total: e.total_size, backed: e.backed_bytes, excluded: e.excluded_bytes, share: e.pct_excluded, files: e.total_files, backedFiles: e.backed_files, excludedFiles: e.excluded_files,
  lastBacked: e.last_backed || null, repos: e.repo, backblaze: e.bz_backed_bytes, modified: e.mtime,
});

/** "Not backed up" includes what is only partly in a backup, new, or not counted yet. An empty folder has nothing to back up. */
export const shows = (show: Shown, { status }: Row): boolean =>
  show === "all" || status === "drive" || (status !== "empty" && (show === "backed" ? status === "backed" || status === "partial" : status !== "backed"));

const TONE: Record<Row["status"], Tone> = { backed: "ok", excluded: "danger", partial: "warn", new: "accent", drive: "neutral", counting: "neutral", not_counted: "neutral", other_disk: "neutral", empty: "neutral" };
export const statusPill = (status: Row["status"]): Pill => ({ label: say({ key: `excluded:status.${status}` }), tone: TONE[status] });

export const asText = ({ path, computer }: BackedUpAs): string =>
  say(computer ? { key: "excluded:asOn", values: { path, computer } } : { key: "excluded:as", values: { path } });

function whyUnknown({ unknown, used }: Row): string | null {
  if (unknown === "not_counted") return used ? say({ key: "excluded:unknownTip.used", values: { size: format.size(used) } }) : null;
  return unknown === "other_disk" || unknown === "not_indexed" ? say({ key: `excluded:unknownTip.${unknown}` }) : null;
}

const size = (id: string, title: Column<Row>["title"], tip: NonNullable<Column<Row>["tip"]>, of: (row: Row) => number): Column<Row> => ({ id, title, tip, min: 5.5, cell: { kind: "size", value: (r) => of(r) || NOTHING } });
const count = (id: string, title: Column<Row>["title"], of: (row: Row) => number): Column<Row> => ({ id, title, cell: { kind: "count", value: (r) => of(r) || NOTHING } });

/** `drives`: the list of drives and places, always by name. `scanning`: KopiaLens counts folders itself. */
export function excludedTable({ repo, drives, scanning }: { repo: string; drives: boolean; scanning: boolean }): TableSpec<Row> {
  const one = (run: (row: Row) => void | Promise<void>) => ([row]: readonly Row[]) => row && run(row);
  const wholeDrive = ([row]: readonly Row[]): Text | null => (row?.status === "drive" ? { key: "excluded:notADrive" } : null);
  const open: Action<Row> = { id: "open", icon: FolderOpen, label: () => ({ key: "tree:open" }), applies: ([row]) => !!row?.folder, run: one((row) => openLocation(repo, row.path)) };
  const details: Action<Row> = { id: "details", icon: Info, label: () => ({ key: "files:details" }), run: one((row) => showExcludedDetails(repo, row)) };
  const countIt: Action<Row> = { id: "count-size", icon: Calculator, label: () => ({ key: "excluded:actions.count" }), applies: ([row]) => scanning && !!row?.folder, run: one((row) => countSize(repo, row.path)) };
  const backUp: Action<Row> = { id: "back-up", icon: UploadSimple, label: () => ({ key: "excluded:actions.backUp" }), run: one((row) => showBackUp(row.path)) };
  const exclude: Action<Row> = {
    id: "exclude", icon: Prohibit, label: () => ({ key: "files:exclude" }), blocked: wholeDrive, run: one((row) => showExclude(repo, [{ path: row.backupPath, folder: row.folder, source: null }])),
  };
  const policy: Action<Row> = { id: "policy", icon: SlidersHorizontal, label: () => ({ key: "excluded:actions.policy" }), run: one((row) => showPolicyFor(repo, null, row.backupPath)) };
  const copy: Action<Row> = { id: "copy-path", icon: Copy, label: () => ({ key: "files:copyPath" }), run: one((row) => copyText(row.path)) };
  return {
    // Drives keep their order by name whatever the folders are sorted by.
    id: drives ? "excluded-locations" : "excluded", rowId: (r) => r.path, sort: drives ? { column: "name", descending: false } : { column: "excluded", descending: true }, select: "one", empty: "excluded:empty",
    open: (row) => { if (row.folder) openLocation(repo, row.path); }, actions: [open, details, countIt, null, backUp, exclude, policy, null, copy],
    columns: [
      { id: "name", title: "excluded:columns.name", card: "title", grows: true, min: 15, max: 70, cell: { kind: "name", value: (r) => r.name, folder: (r) => r.folder, note: (r) => r.as && asText(r.as) } },
      { id: "status", title: "excluded:columns.status", card: "note", cell: { kind: "pills", value: (r) => [statusPill(r.status)] }, sort: { by: "value", key: (r) => r.status } },
      { id: "total", title: "excluded:columns.total", tip: "excluded:tips.total", card: "value", align: "end", min: 6, raw: (r) => (r.unknown ? null : r.total), sort: { by: "value", key: (r) => (r.unknown ? -1 : r.total) },
        cell: { kind: "text", value: (r) => (r.unknown ? say({ key: `excluded:unknown.${r.unknown}` }) : r.total ? format.size(r.total) : NOTHING), tone: (r) => (r.unknown ? "neutral" : undefined), tip: whyUnknown } },
      size("backed", "excluded:columns.backed", "excluded:tips.backed", (r) => r.backed),
      size("excluded", "excluded:columns.excluded", "excluded:tips.excluded", (r) => r.excluded),
      { id: "share", title: "excluded:columns.share", tip: "excluded:tips.share", cell: { kind: "percent", value: (r) => r.share ?? NOTHING } },
      count("files", "excluded:columns.files", (r) => r.files),
      count("backed_files", "excluded:columns.backedFiles", (r) => r.backedFiles),
      count("excluded_files", "excluded:columns.excludedFiles", (r) => r.excludedFiles),
      { id: "last_backed", title: "excluded:columns.lastBacked", tip: "excluded:tips.lastBacked", cell: { kind: "time", value: (r) => r.lastBacked ?? NOTHING } },
      { id: "repo", title: "excluded:columns.repo", tip: "excluded:tips.repo", cell: { kind: "text", value: (r) => r.repos || NOTHING } },
      { id: "backblaze", title: "excluded:columns.backblaze", tip: "excluded:tips.backblaze", min: 5.5, cell: { kind: "size", value: (r) => r.backblaze || null } },
      { id: "modified", title: "excluded:columns.modified", cell: { kind: "time", value: (r) => r.modified ?? NOTHING } },
    ],
  };
}
