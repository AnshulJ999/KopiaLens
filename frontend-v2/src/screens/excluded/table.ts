import { Calculator, ClockCounterClockwise, Copy, FolderOpen, Info, Prohibit, SlidersHorizontal, UploadSimple } from "@phosphor-icons/react";
import type { Action } from "@/actions/action";
import { nameOf, separatorOf, withoutEnd } from "@/format/paths";
import * as format from "@/format/format";
import { showExclude } from "@/panels/exclude/Exclude";
import { showBackUp } from "@/panels/excluded/BackUp";
import { showExcludedDetails } from "@/panels/excluded/Details";
import { showPolicy, showPolicyFor } from "@/panels/policy/PolicyPanel";
import { say, type Text } from "@/text/text";
import { copyText } from "@/ui/copy";
import { type Branch, type Column, NOTHING, type Pill, type TableSpec, type Tone } from "@/ui/table/columns";
import { type BackedUpAs, countSize, type Drive, type Entry, openLocation, type Shown, unfold } from "./data";
import { openEarlier } from "./days";
import { type Place, reasonsTip, type WhyLook, whyLine } from "./why";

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
  /** Whether its reasons show below it. Undefined: it has none to show. */
  branch: Branch;
  /** The line below a folder that stands for one reason, or for what is new or changed in it. */
  part: { id: string; places: readonly Place[] } | null;
}
export const rowIdOf = ({ drive, path, part }: Pick<Row, "drive" | "path" | "part">): string => drive + path + (part ? `|${part.id}` : "");

const UNKNOWN = ["counting", "not_counted", "other_disk", "not_indexed", "damaged"] as const;
const unknownOf = (state: string, counting = false): Row["unknown"] => (counting ? "counting" : UNKNOWN.find((u) => u === state) ?? null);
export const join = (folder: string, name: string): string => { const separator = separatorOf(folder); const start = withoutEnd(folder); return start.endsWith(separator) ? start + name : start + separator + name; };

export const driveRow = (d: Drive): Row => ({
  drive: d.computer ? d.drive ?? "" : "", computer: d.computer?.name ?? null, states: d.states, reasons: d.reasons ?? null, rule: null, state: null, limit: null, listed: d.states ? d.counted_at : null, branch: null, part: null,
  path: d.path, backupPath: d.backed_up_as?.path ?? d.path, name: withoutEnd(d.path), folder: true, status: "drive", unknown: unknownOf(d.state, d.counting), used: d.used, as: d.backed_up_as,
  total: d.total_size ?? 0, backed: d.backed_bytes, excluded: d.excluded_bytes, share: d.total_size ? (d.excluded_bytes / d.total_size) * 100 : null,
  files: d.total_files ?? 0, backedFiles: d.backed_files, excludedFiles: d.excluded_files, lastBacked: null, repos: "", backblaze: d.bz_backed_bytes, modified: null,
});
export const entryRow = (folder: string, as: BackedUpAs | null, drive: string, computer: string | null) => (e: Entry): Row => ({
  drive, computer, states: e.states, reasons: e.reasons ?? null, rule: e.rule ?? null, state: e.state ?? null, limit: e.limit ?? null, listed: null, branch: null, part: null,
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

/** Opens the policy a rule stands in: that of the open repository, if it has the rule. */
function openRule(repo: string, places: readonly Place[]): void {
  const place = places.find((p) => p.repo === repo) ?? places[0];
  if (place?.policy) showPolicy(place.repo, place.policy);
}

/**
 * `drives`: the list of drives and places, always by name. `scanning`: KopiaLens counts folders itself. `lists`: drives
 * have lists, so the reasons are known. `look`: how the reasons are written; `late`: they stand beside the figures.
 */
export function excludedTable({ repo, drives, scanning, lists, look, late }: { repo: string; drives: boolean; scanning: boolean; lists: boolean; look: WhyLook; late: boolean }): TableSpec<Row> {
  const one = (run: (row: Row) => void | Promise<void>) => ([row]: readonly Row[]) => row && run(row);
  const wholeDrive = ([row]: readonly Row[]): Text | null => (row?.status === "drive" ? { key: "excluded:notADrive" } : null);
  // What is done with a path is done on this computer.
  const isThing = ([row]: readonly Row[]) => !!row && !row.part;
  const isHere = ([row]: readonly Row[]) => !!row && !row.computer && !row.part;
  const open: Action<Row> = { id: "open", icon: FolderOpen, label: () => ({ key: "tree:open" }), applies: ([row]) => !!row?.folder && !row.part, run: one((row) => openLocation(repo, row.path, row.drive)) };
  const details: Action<Row> = { id: "details", icon: Info, label: () => ({ key: "files:details" }), applies: isThing, run: one((row) => showExcludedDetails(repo, row)) };
  const earlier: Action<Row> = { id: "earlier", icon: ClockCounterClockwise, label: () => ({ key: "excluded:days.menu" }), applies: ([row]) => row?.status === "drive" && row.listed !== null, run: one((row) => openEarlier(repo, row.path, row.drive)) };
  const countIt: Action<Row> = { id: "count-size", icon: Calculator, label: () => ({ key: "excluded:actions.count" }), applies: ([row]) => scanning && !!row?.folder && !row.states, run: one((row) => countSize(repo, row.path)) };
  const backUp: Action<Row> = { id: "back-up", icon: UploadSimple, label: () => ({ key: "excluded:actions.backUp" }), applies: isHere, run: one((row) => showBackUp(row.path)) };
  const exclude: Action<Row> = {
    id: "exclude", icon: Prohibit, label: () => ({ key: "files:exclude" }), applies: isHere, blocked: wholeDrive, run: one((row) => showExclude(repo, [{ path: row.backupPath, folder: row.folder, source: null }])),
  };
  const policy: Action<Row> = { id: "policy", icon: SlidersHorizontal, label: () => ({ key: "excluded:actions.policy" }), applies: isHere, run: one((row) => showPolicyFor(repo, null, row.backupPath)) };
  const ruleOf = ([row]: readonly Row[]) => row?.part && row.rule;
  const openPolicy: Action<Row> = { id: "open-rule", icon: SlidersHorizontal, label: () => ({ key: "excluded:why.openPolicy" }), applies: (rows) => !!ruleOf(rows) && !!rows[0]?.part?.places.some((p) => p.policy), run: one((row) => openRule(repo, row.part?.places ?? [])) };
  const copyRule: Action<Row> = { id: "copy-rule", icon: Copy, label: () => ({ key: "excluded:why.copyRule" }), applies: (rows) => !!ruleOf(rows), run: one((row) => copyText(row.rule ?? "")) };

  const why: Column<Row>[] = !lists || look === "name" ? [] : [{
    id: "why", title: "excluded:columns.why", tip: "excluded:tips.why", ...(look === "today" ? { min: 9, max: 24 } : look === "kind" ? { min: 5, max: 8.5 } : { min: 6, max: 8.5 }),
    cell: { kind: "text", value: (r) => whyLine(r, look) ?? NOTHING, tip: (r) => reasonsTip(r, look) },
  }];
  const note = (r: Row): string | null => {
    if (drives && r.computer) return say({ key: "excluded:on", values: { computer: r.computer } });
    if (r.as) return asText(r.as);
    const said = look === "name" && lists && !r.part ? whyLine(r, "rule") : null;
    return said && say({ key: "excluded:reason.by", values: { reason: said } });
  };

  return {
    // Drives keep their order by name whatever the folders are sorted by.
    id: drives ? "excluded-locations" : "excluded", rowId: rowIdOf, sort: drives ? { column: "name", descending: false } : { column: "excluded", descending: true }, select: "one", empty: "excluded:empty",
    faded: (r) => r.part !== null,
    // With reasons below them, the rows come in their order (`Excluded`).
    ...(lists && { order: "given" as const }),
    open: (row) => { if (row.part) openRule(repo, row.part.places); else if (row.folder) openLocation(repo, row.path, row.drive); else showExcludedDetails(repo, row); },
    actions: [open, details, earlier, countIt, openPolicy, copyRule, null, backUp, exclude, policy],
    copy: { path: (r) => (r.part ? null : r.path), name: (r) => (r.part ? r.rule : nameOf(r.path)) },
    columns: [
      { id: "name", title: "excluded:columns.name", card: "title", grows: true, min: 15, max: 70,
        cell: { kind: "name", value: (r) => r.name, folder: (r) => r.folder, note, bare: (r) => r.part !== null, level: (r) => (r.part ? 1 : 0), ...(lists && { branch: (r: Row) => r.branch, toggle: (r: Row) => unfold(rowIdOf(r)) }) } },
      { id: "status", title: "excluded:columns.status", card: "note", cell: { kind: "pills", value: (r) => (r.part ? NOTHING : [statusPill(r.status)]) }, sort: { by: "value", key: (r) => r.status } },
      ...(late ? [] : why),
      { id: "total", title: "excluded:columns.total", tip: "excluded:tips.total", card: "value", align: "end", min: 6, raw: (r) => (r.unknown ? null : r.total), sort: { by: "value", key: (r) => (r.unknown ? -1 : r.total) },
        cell: { kind: "text", value: (r) => (r.unknown ? say({ key: `excluded:unknown.${r.unknown}` }) : r.total ? format.size(r.total) : NOTHING), tone: (r) => (r.unknown ? (r.unknown === "damaged" ? "warn" : "neutral") : undefined), tip: whyUnknown } },
      size("backed", "excluded:columns.backed", "excluded:tips.backed", (r) => r.backed),
      size("excluded", "excluded:columns.excluded", "excluded:tips.excluded", (r) => r.excluded),
      { id: "share", title: "excluded:columns.share", tip: "excluded:tips.share", cell: { kind: "percent", value: (r) => r.share ?? NOTHING } },
      ...(late ? why : []),
      count("files", "excluded:columns.files", (r) => r.files),
      count("backed_files", "excluded:columns.backedFiles", (r) => r.backedFiles),
      count("excluded_files", "excluded:columns.excludedFiles", (r) => r.excludedFiles),
      { id: "last_backed", title: "excluded:columns.lastBacked", tip: "excluded:tips.lastBacked", cell: { kind: "time", value: (r) => r.lastBacked ?? NOTHING } },
      { id: "repo", title: "excluded:columns.repo", tip: "excluded:tips.repo", cell: { kind: "text", value: (r) => r.repos || NOTHING } },
      { id: "backblaze", title: "excluded:columns.backblaze", tip: "excluded:tips.backblaze", min: 5.5, cell: { kind: "size", value: (r) => r.backblaze || (r.part ? NOTHING : null) } },
      { id: "modified", title: "excluded:columns.modified", cell: { kind: "time", value: (r) => r.modified ?? NOTHING } },
      ...(lists && drives ? [{ id: "listed", title: "excluded:columns.listed", tip: "excluded:tips.listed", cell: { kind: "time", fresh: true, value: (r) => r.listed ?? NOTHING } } satisfies Column<Row>] : []),
    ],
  };
}
