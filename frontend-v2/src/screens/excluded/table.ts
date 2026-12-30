import { Calculator, ClockCounterClockwise, FolderOpen, Info, Lifebuoy, Prohibit, Question, SlidersHorizontal, UploadSimple } from "@phosphor-icons/react";
import type { Action } from "@/actions/action";
import { nameOf, separatorOf, withoutEnd } from "@/format/paths";
import * as format from "@/format/format";
import { showExclude } from "@/panels/exclude/Exclude";
import { showBackUp } from "@/panels/excluded/BackUp";
import { showExcludedDetails } from "@/panels/excluded/Details";
import { showPolicyFor } from "@/panels/policy/PolicyPanel";
import { openRecovery } from "@/screens/tools/data";
import { say, type Text } from "@/text/text";
import { type Column, NOTHING, type Pill, type TableSpec, type Tone } from "@/ui/table/columns";
import { type BackedUpAs, countSize, type Drive, type Entry, openLocation, type Shown } from "./data";
import { openEarlier } from "./days";
import { isExplained, mainReason, moreReasons, type WhyLook } from "./why";
import { showWhy } from "./WhyWindow";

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
  /** On a drive with a list: files and bytes by what they are to the backups. */
  states: Entry["states"];
  /** Why a folder's parts aren't in a backup, or the rule that leaves a file out. */
  reasons: NonNullable<Entry["reasons"]> | null;
  rule: string | null;
  state: NonNullable<Entry["state"]> | null;
  limit: NonNullable<Entry["limit"]> | null;
  listed: number | null;
}

const UNKNOWN = ["counting", "not_counted", "other_disk", "not_indexed", "damaged"] as const;
const unknownOf = (state: string, counting = false): Row["unknown"] => (counting ? "counting" : UNKNOWN.find((u) => u === state) ?? null);
export const join = (folder: string, name: string): string => { const separator = separatorOf(folder); const start = withoutEnd(folder); return start.endsWith(separator) ? start + name : start + separator + name; };

export const driveRow = (d: Drive): Row => ({
  drive: d.computer ? d.drive ?? "" : "", computer: d.computer?.name ?? null, states: d.states, reasons: d.reasons ?? null, rule: null, state: null, limit: null, listed: d.states ? d.counted_at : null,
  path: d.path, backupPath: d.backed_up_as?.path ?? d.path, name: withoutEnd(d.path), folder: true, status: "drive", unknown: unknownOf(d.state, d.counting), used: d.used, as: d.backed_up_as,
  total: d.total_size ?? 0, backed: d.backed_bytes, excluded: d.excluded_bytes, share: d.total_size ? (d.excluded_bytes / d.total_size) * 100 : null,
  files: d.total_files ?? 0, backedFiles: d.backed_files, excludedFiles: d.excluded_files, lastBacked: null, repos: "", backblaze: d.bz_backed_bytes, modified: null,
});
export const entryRow = (folder: string, as: BackedUpAs | null, drive: string, computer: string | null) => (e: Entry): Row => ({
  drive, computer, states: e.states, reasons: e.reasons ?? null, rule: e.rule ?? null, state: e.state ?? null, limit: e.limit ?? null, listed: null,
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

/** Where a row stands on screen, for what opens beside it: at its status, if that is there. */
function placeOf(row: Row): DOMRect {
  const drawn = [...document.querySelectorAll<HTMLElement>("[data-row]")].find((e) => e.dataset.row === row.drive + row.path && e.offsetParent);
  return (drawn?.querySelector(".kl-opens") ?? drawn ?? document.body).getBoundingClientRect();
}

const size = (id: string, title: Column<Row>["title"], tip: NonNullable<Column<Row>["tip"]>, of: (row: Row) => number): Column<Row> => ({ id, title, tip, min: 5.5, cell: { kind: "size", value: (r) => of(r) || NOTHING } });
const count = (id: string, title: Column<Row>["title"], of: (row: Row) => number): Column<Row> => ({ id, title, cell: { kind: "count", value: (r) => of(r) || NOTHING } });

/**
 * `drives`: the list of drives and places, always by name. `scanning`: KopiaLens counts folders itself. `lists`: drives
 * have lists, so the reasons are known. `look`: whether the main one has a column.
 */
export function excludedTable({ repo, drives, scanning, lists, look }: { repo: string; drives: boolean; scanning: boolean; lists: boolean; look: WhyLook }): TableSpec<Row> {
  const one = (run: (row: Row) => void | Promise<void>) => ([row]: readonly Row[]) => row && run(row);
  const wholeDrive = ([row]: readonly Row[]): Text | null => (row?.status === "drive" ? { key: "excluded:notADrive" } : null);
  // What is done with a path is done on this computer.
  const isHere = ([row]: readonly Row[]) => !!row && !row.computer;
  const open: Action<Row> = { id: "open", icon: FolderOpen, label: () => ({ key: "tree:open" }), applies: ([row]) => !!row?.folder, run: one((row) => openLocation(repo, row.path, row.drive)) };
  const details: Action<Row> = { id: "details", icon: Info, label: () => ({ key: "files:details" }), run: one((row) => showExcludedDetails(repo, row)) };
  const seeWhy: Action<Row> = { id: "why", icon: Question, label: () => ({ key: "excluded:actions.why" }), applies: ([row]) => lists && !!row && isExplained(row), run: one((row) => showWhy(repo, row, placeOf(row))) };
  const earlier: Action<Row> = { id: "earlier", icon: ClockCounterClockwise, label: () => ({ key: "excluded:days.menu" }), applies: ([row]) => row?.status === "drive" && row.listed !== null, run: one((row) => openEarlier(repo, row.path, row.drive)) };
  const ifItFails: Action<Row> = { id: "if-it-fails", icon: Lifebuoy, label: () => ({ key: "excluded:actions.ifItFails" }), applies: ([row]) => row?.status === "drive" && row.listed !== null, run: one((row) => openRecovery(repo, row.path, row.drive)) };
  const countIt: Action<Row> = { id: "count-size", icon: Calculator, label: () => ({ key: "excluded:actions.count" }), applies: ([row]) => scanning && !!row?.folder && !row.states, run: one((row) => countSize(repo, row.path)) };
  const backUp: Action<Row> = { id: "back-up", icon: UploadSimple, label: () => ({ key: "excluded:actions.backUp" }), applies: (rows) => isHere(rows) && !NOTHING_TO_SAVE.includes(rows[0]?.status ?? "empty") && rows[0]?.status !== "backed", run: one((row) => showBackUp(repo, row)) };
  const exclude: Action<Row> = {
    id: "exclude", icon: Prohibit, label: () => ({ key: "files:exclude" }), applies: isHere, blocked: wholeDrive, run: one((row) => showExclude(repo, [{ path: row.backupPath, folder: row.folder, source: null }])),
  };
  const policy: Action<Row> = { id: "policy", icon: SlidersHorizontal, label: () => ({ key: "excluded:actions.policy" }), applies: isHere, run: one((row) => showPolicyFor(repo, null, row.backupPath)) };
  const explain = (row: Row) => (lists && isExplained(row) ? (from: DOMRect) => showWhy(repo, row, from) : null);
  const why: Column<Row>[] = lists && look === "rule" ? [{
    id: "why", title: "excluded:columns.why", tip: "excluded:tips.why", min: 6, max: 13.5, sort: { by: "value", key: (r) => mainReason(r)[0]?.label ?? "" },
    cell: { kind: "pills", value: (r) => { const main = mainReason(r); return main.length ? main : NOTHING; }, more: moreReasons, open: explain },
  }] : [];
  const note = (r: Row): string | null => (drives && r.computer ? say({ key: "excluded:on", values: { computer: r.computer } }) : r.as ? asText(r.as) : null);

  return {
    // Drives keep their order by name whatever the folders are sorted by.
    id: drives ? "excluded-locations" : "excluded", rowId: (r) => r.drive + r.path, sort: drives ? { column: "name", descending: false } : { column: "excluded", descending: true }, select: "one", empty: "excluded:empty",
    open: (row) => { if (row.folder) openLocation(repo, row.path, row.drive); else showExcludedDetails(repo, row); },
    actions: [open, details, seeWhy, earlier, ifItFails, countIt, null, backUp, exclude, policy],
    copy: { path: (r) => r.path, name: (r) => nameOf(r.path) },
    columns: [
      { id: "name", title: "excluded:columns.name", card: "title", grows: true, min: 15, max: 70,
        cell: { kind: "name", value: (r) => r.name, folder: (r) => r.folder, note } },
      { id: "status", title: "excluded:columns.status", ...(lists && look === "status" && { tip: "excluded:tips.status" as const }), card: "note", sort: { by: "value", key: (r) => r.status }, cell: { kind: "pills", value: (r) => [statusPill(r.status)], ...(look === "status" && { open: explain }) } },
      ...why,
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
