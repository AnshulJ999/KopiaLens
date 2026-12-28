import { Calculator, FolderOpen, Info, Prohibit, SlidersHorizontal, UploadSimple } from "@phosphor-icons/react";
import type { Action } from "@/actions/action";
import { separatorOf, withoutEnd } from "@/format/paths";
import * as format from "@/format/format";
import { showExclude } from "@/panels/exclude/Exclude";
import { showBackUp } from "@/panels/excluded/BackUp";
import { showExcludedDetails } from "@/panels/excluded/Details";
import { showPolicyFor } from "@/panels/policy/PolicyPanel";
import { say, type Text } from "@/text/text";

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
  unknown: "counting" | "not_counted" | "other_disk" | "not_indexed" | "damaged" | null;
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
  /** The drive's id, where it belongs to another computer, and what that is called. */
  drive: string;
  computer: string | null;
  /** On a drive with a list: files and bytes by what they are to the backups, and why something isn't in one. */
  states: Entry["states"];
  why: string | null;
  state: NonNullable<Entry["state"]> | null;
  limit: NonNullable<Entry["limit"]> | null;
  listed: number | null;
}

const UNKNOWN = ["counting", "not_counted", "other_disk", "not_indexed", "damaged"] as const;
const unknownOf = (state: string, counting = false): Row["unknown"] => (counting ? "counting" : UNKNOWN.find((u) => u === state) ?? null);
const join = (folder: string, name: string) => { const separator = separatorOf(folder); const start = withoutEnd(folder); return start.endsWith(separator) ? start + name : start + separator + name; };

/** What isn't in a backup, or not as it is now, the most telling first. */
const OPEN = ["missed", "left_out", "nowhere", "new", "changed"] as const;

/** "left out 3.1 GB · new 20 MB", and where all the files are empty, how many: "missing 3 files" */
const openParts = (states: Entry["states"]): string[] =>
  OPEN.flatMap((state) => {
    const [files, bytes] = states?.[state] ?? [0, 0];
    const size = bytes ? format.size(bytes) : say({ key: "files:count", values: { count: files, shown: format.count(files) } });
    return files ? [say({ key: `excluded:part.${state}`, values: { size } })] : [];
  });

function whyOf(e: Entry): string | null {
  if (e.is_dir) return openParts(e.states).slice(0, 2).join(" · ") || null;
  if (e.limit) return say({ key: `excluded:why.${e.limit}` });
  if (e.rule) return e.rule;
  return e.state && e.state !== "backed" ? say({ key: `excluded:why.${e.state}` }) : null;
}

export const driveRow = (d: Drive): Row => ({
  drive: d.computer ? d.drive ?? "" : "", computer: d.computer?.name ?? null, states: d.states, why: openParts(d.states).slice(0, 2).join(" · ") || null, state: null, limit: null, listed: d.states ? d.counted_at : null,
  path: d.path, backupPath: d.backed_up_as?.path ?? d.path, name: withoutEnd(d.path), folder: true, status: "drive", unknown: unknownOf(d.state, d.counting), used: d.used, as: d.backed_up_as,
  total: d.total_size ?? 0, backed: d.backed_bytes, excluded: d.excluded_bytes, share: d.total_size ? (d.excluded_bytes / d.total_size) * 100 : null,
  files: d.total_files ?? 0, backedFiles: d.backed_files, excludedFiles: d.excluded_files, lastBacked: null, repos: "", backblaze: d.bz_backed_bytes, modified: null,
});
export const entryRow = (folder: string, as: BackedUpAs | null, drive: string, computer: string | null) => (e: Entry): Row => ({
  drive, computer, states: e.states, why: whyOf(e), state: e.state ?? null, limit: e.limit ?? null, listed: null,
  path: join(folder, e.name), backupPath: join(as?.path ?? folder, e.name), name: e.name, folder: e.is_dir, status: e.status, unknown: e.is_uncounted ? "not_counted" : unknownOf(e.status), used: 0, as: null,
  total: e.total_size, backed: e.backed_bytes, excluded: e.excluded_bytes, share: e.pct_excluded, files: e.total_files, backedFiles: e.backed_files, excludedFiles: e.excluded_files,
  lastBacked: e.last_backed || null, repos: e.repo, backblaze: e.bz_backed_bytes, modified: e.mtime,
});

const IN_BACKUP: readonly Row["status"][] = ["backed", "partial", "changed"];
/** Nothing of it could be missing from a backup. */
const NOTHING_TO_SAVE: readonly Row["status"][] = ["empty", "repository"];

/** "Not backed up" includes what is only partly in a backup, new, or not counted yet. */
export const shows = (show: Shown, { status }: Row): boolean =>
  show === "all" || status === "drive" || (!NOTHING_TO_SAVE.includes(status) && (show === "backed" ? IN_BACKUP.includes(status) : status !== "backed"));

const TONE: Record<Row["status"], Tone> = {
  backed: "ok", excluded: "danger", partial: "warn", new: "accent", changed: "accent", missed: "danger", repository: "neutral", drive: "neutral", counting: "neutral", not_counted: "neutral", other_disk: "neutral", unreadable: "warn", in_cloud: "neutral", empty: "neutral",
};
export const statusPill = (status: Row["status"]): Pill => ({ label: say({ key: `excluded:status.${status}` }), tone: TONE[status] });

export const asText = ({ path, computer }: BackedUpAs): string =>
  say(computer ? { key: "excluded:asOn", values: { path, computer } } : { key: "excluded:as", values: { path } });

function whyUnknown({ unknown, used }: Row): string | null {
  if (unknown === "not_counted") return used ? say({ key: "excluded:unknownTip.used", values: { size: format.size(used) } }) : null;
  return unknown && unknown !== "counting" ? say({ key: `excluded:unknownTip.${unknown}` }) : null;
}

const size = (id: string, title: Column<Row>["title"], tip: NonNullable<Column<Row>["tip"]>, of: (row: Row) => number): Column<Row> => ({ id, title, tip, min: 5.5, cell: { kind: "size", value: (r) => of(r) || NOTHING } });
const count = (id: string, title: Column<Row>["title"], of: (row: Row) => number): Column<Row> => ({ id, title, cell: { kind: "count", value: (r) => of(r) || NOTHING } });

/** `drives`: the list of drives and places, always by name. `scanning`: KopiaLens counts folders itself. `lists`: drives have lists, so the reasons are known. */
export function excludedTable({ repo, drives, scanning, lists }: { repo: string; drives: boolean; scanning: boolean; lists: boolean }): TableSpec<Row> {
  const one = (run: (row: Row) => void | Promise<void>) => ([row]: readonly Row[]) => row && run(row);
  const wholeDrive = ([row]: readonly Row[]): Text | null => (row?.status === "drive" ? { key: "excluded:notADrive" } : null);
  // What is done with a path is done on this computer.
  const isHere = ([row]: readonly Row[]) => !row?.computer;
  const open: Action<Row> = { id: "open", icon: FolderOpen, label: () => ({ key: "tree:open" }), applies: ([row]) => !!row?.folder, run: one((row) => openLocation(repo, row.path, row.drive)) };
  const details: Action<Row> = { id: "details", icon: Info, label: () => ({ key: "files:details" }), run: one((row) => showExcludedDetails(repo, row)) };
  const countIt: Action<Row> = { id: "count-size", icon: Calculator, label: () => ({ key: "excluded:actions.count" }), applies: ([row]) => scanning && !!row?.folder && !row.states, run: one((row) => countSize(repo, row.path)) };
  const backUp: Action<Row> = { id: "back-up", icon: UploadSimple, label: () => ({ key: "excluded:actions.backUp" }), applies: isHere, run: one((row) => showBackUp(row.path)) };
  const exclude: Action<Row> = {
    id: "exclude", icon: Prohibit, label: () => ({ key: "files:exclude" }), applies: isHere, blocked: wholeDrive, run: one((row) => showExclude(repo, [{ path: row.backupPath, folder: row.folder, source: null }])),
  };
  const policy: Action<Row> = { id: "policy", icon: SlidersHorizontal, label: () => ({ key: "excluded:actions.policy" }), applies: isHere, run: one((row) => showPolicyFor(repo, null, row.backupPath)) };

  return {
    // Drives keep their order by name whatever the folders are sorted by.
    id: drives ? "excluded-locations" : "excluded", rowId: (r) => r.drive + r.path, sort: drives ? { column: "name", descending: false } : { column: "excluded", descending: true }, select: "one", empty: "excluded:empty",
    open: (row) => { if (row.folder) openLocation(repo, row.path, row.drive); else showExcludedDetails(repo, row); }, actions: [open, details, countIt, null, backUp, exclude, policy], copy: { path: (r) => r.path },
    columns: [
      { id: "name", title: "excluded:columns.name", card: "title", grows: true, min: 15, max: 70, cell: { kind: "name", value: (r) => r.name, folder: (r) => r.folder, note: (r) => (drives && r.computer ? say({ key: "excluded:on", values: { computer: r.computer } }) : r.as && asText(r.as)) } },
      { id: "status", title: "excluded:columns.status", card: "note", cell: { kind: "pills", value: (r) => [statusPill(r.status)] }, sort: { by: "value", key: (r) => r.status } },
      ...(lists ? [{ id: "why", title: "excluded:columns.why", tip: "excluded:tips.why", min: 9, max: 24, cell: { kind: "text", value: (r) => r.why ?? NOTHING, tip: (r) => openParts(r.states).join(" · ") || r.why } } satisfies Column<Row>] : []),
      { id: "total", title: "excluded:columns.total", tip: "excluded:tips.total", card: "value", align: "end", min: 6, raw: (r) => (r.unknown ? null : r.total), sort: { by: "value", key: (r) => (r.unknown ? -1 : r.total) },
        cell: { kind: "text", value: (r) => (r.unknown ? say({ key: `excluded:unknown.${r.unknown}` }) : r.total ? format.size(r.total) : NOTHING), tone: (r) => (r.unknown ? (r.unknown === "damaged" ? "warn" : "neutral") : undefined), tip: whyUnknown } },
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
      ...(lists && drives ? [{ id: "listed", title: "excluded:columns.listed", tip: "excluded:tips.listed", cell: { kind: "time", fresh: true, value: (r) => r.listed ?? NOTHING } } satisfies Column<Row>] : []),
    ],
  };
}
