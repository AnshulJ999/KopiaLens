import type { SavedLayout } from "./columns";

/**
 * How people arranged their tables in the classic page, in this page's own terms, so nobody starts
 * over. That page saves a table's whole layout each time it draws it, so only what differs from how
 * the table came counts as a choice. Widths are left out, and so is its "Fit" for them: columns fit
 * what they hold here anyway, and without the widths beside it that would push the last ones out of view.
 */
interface ClassicLayout {
  columns?: { field?: string; visible?: boolean }[];
  sort?: { column: string; dir: string }[];
  kl?: { align?: Record<string, string>; tableAlign?: string; frozen?: string[]; time?: Record<string, { mode?: string; title?: string }> };
}

interface Twin {
  /** The names it is saved under there. */
  of: readonly string[];
  /** Its columns there in their usual order: "field>id" where the names differ, "~" before one that is off until it is turned on. */
  columns: string;
  /** The orders it comes in; left out where that page doesn't keep one. */
  sorts?: readonly string[];
}

const SNAPSHOTS: Twin = {
  of: ["snapshotsTable"], columns: "source start_time ~age description logical physical accum churn reclaimable files dirs retention pins id",
  sorts: ["start_time desc", "reclaimable desc"],
};
const SEARCH: Twin = { of: ["searchTable"], columns: "full_path size physical sources stored_all>stored frees_all>frees ext versions copies last_seen first_seen in_latest source" };
const EXCLUDED = "name status total_size>total backed_bytes>backed excluded_bytes>excluded pct_excluded>share total_files>files backed_files excluded_files last_backed repo bz_backed_bytes>backblaze mtime>modified";
const CHURN = "bytes per_day versions rewrite files logical size_now physical_latest";

const TWINS: Readonly<Record<string, Twin>> = {
  dashboard: {
    of: ["dashboardTable"], sorts: ["source asc"],
    columns: "source owner snaps files_latest files_distinct physical accum repo_pct freeable dedup logical_latest physical_latest last_time next_snapshot pins _actions>actions",
  },
  snapshots: SNAPSHOTS,
  "snapshots-all": SNAPSHOTS,
  simulate: { of: ["simulateTable"], columns: "source total_snapshots keep_snapshots delete_snapshots reclaim pins", sorts: ["reclaim desc"] },
  "simulate-snapshots": { of: ["simulateSnapsTable"], columns: "start_time kept reasons frees description pins id", sorts: ["kept asc"] },
  tree: { of: ["treeTable"], columns: "name size physical physical_all reclaim pct files versions modified last_seen ~ext ~src_count ~type", sorts: ["size desc"] },
  search: SEARCH,
  "search-all": SEARCH,
  "search-folders": {
    of: ["groupTable"], sorts: ["physical desc"],
    columns: "~repo folder physical physical_all logical sources files folder_versions deleted_files deleted_pct avg_size reclaim_val last_seen",
  },
  "old-versions": { of: ["searchViewTable"], columns: "full_path source first size frees versions _prune>prune", sorts: ["frees desc"] },
  "churn-source": { of: ["churnTable_source"], columns: `source ${CHURN} physical_all top_folder`, sorts: ["bytes desc"] },
  "churn-folder": { of: ["churnTable_folder"], columns: `folder ${CHURN} physical_all source_count`, sorts: ["bytes desc"] },
  "churn-ext": { of: ["churnTable_ext"], columns: `ext ${CHURN}`, sorts: ["bytes desc"] },
  excluded: { of: ["excludedTable"], columns: EXCLUDED, sorts: ["excluded_bytes desc", "name asc"] },
  "excluded-locations": { of: ["excludedTable"], columns: EXCLUDED },
  tasks: {
    of: ["tasksTable"], sorts: ["start desc"],
    columns: "start status kind description>what repo _took>took _files>files _hashed>hashed _cached>cached _uploaded>uploaded _errors>errors",
  },
  // Backblaze on a Mac has layouts of its own there.
  "bz-dashboard": { of: ["bzDashTable", "bzDashTableMac"], columns: "drive backed_files backed_bytes excluded_files excluded_bytes total auth_files diff", sorts: ["drive asc"] },
  "bz-health": { of: ["bzHealthTable", "bzHealthTableMac"], columns: "drive backed_files auth_files diff", sorts: ["drive asc"] },
  "bz-search": { of: ["bzSearchTable"], columns: "full_path>path size ext excluded>status excl_rule>rule drive" },
  "bz-folders": { of: ["bzGroupTable"], columns: "folder files bytes", sorts: ["bytes desc"] },
  "bz-tree": {
    of: ["bzTreeTable"], sorts: ["name asc", "total_bytes desc"],
    columns: "name status total_bytes>total pct>share backed_bytes>backed excluded_bytes>excluded total_files>files excl_rule>rule",
  },
  "bz-excluded": {
    of: ["bzExcludedTable"], sorts: ["name asc", "excluded_bytes desc"],
    columns: "name status backed_bytes>backed excluded_bytes>excluded backed_files excluded_files excl_rule>rule kopia_backed_bytes>kopia",
  },
  "bz-impact": { of: ["bzImpactTable"], columns: "rule files bytes", sorts: ["bytes desc"] },
  "bz-named": { of: ["bzNamingTable"], columns: "folder status backed_files excluded_files backed_bytes", sorts: ["backed_bytes desc"] },
  "bz-churn": { of: ["bzChurnTable", "bzChurnTableMac"], columns: "folder status count pct backed_now bytes_now delta drive", sorts: ["count desc"] },
  "bz-queue": { of: ["bzQueueTable"], columns: "folder files bytes", sorts: ["bytes desc"] },
  "bz-days": { of: ["bzBackupDaysTable"], columns: "day files bytes", sorts: ["day desc"] },
  "bz-sessions": { of: ["bzSessionsTable"], columns: "started ended>took files bytes", sorts: ["started desc"] },
  "bz-uploads": { of: ["bzUploadsTable"], columns: "date success fail", sorts: ["date desc"] },
};
/** The tables that have a layout there to look at. */
export const HAVE_CLASSIC: readonly string[] = Object.keys(TWINS);

const SIDES: Readonly<Record<string, "start" | "center" | "end">> = { left: "start", center: "center", right: "end" };
const TIMES: Readonly<Record<string, "relative" | "absolute" | "both">> = { rel: "relative", abs: "absolute", both: "both" };

interface Known { id: string; isOff: boolean }
const columnsOf = ({ columns }: Twin): Map<string, Known> => new Map(columns.split(" ").map((text) => {
  const isOff = text.startsWith("~");
  const [field = "", id = field] = (isOff ? text.slice(1) : text).split(">");
  return [field, { id, isOff }];
}));

function chosen(saved: ClassicLayout, twin: Twin): SavedLayout {
  const known = columnsOf(twin);
  const layout: SavedLayout = { version: 1 };
  const columns = (saved.columns ?? []).flatMap(({ field = "", visible }) => { const c = known.get(field); return c ? [{ ...c, isOn: visible !== false }] : []; });

  const order = columns.map((c) => c.id);
  const usual = [...known.values()].map((c) => c.id).filter((id) => order.includes(id));
  if (order.join() !== usual.join()) layout.order = order;
  const hidden = columns.filter((c) => !c.isOff && !c.isOn).map((c) => c.id);
  const shown = columns.filter((c) => c.isOff && c.isOn).map((c) => c.id);
  if (hidden.length) layout.hidden = hidden;
  if (shown.length) layout.shown = shown;

  // Two at once is how a table came: a click on a title leaves one.
  const [by, ...more] = saved.sort ?? [];
  const sorted = by && !more.length ? known.get(by.column) : undefined;
  if (by && sorted && twin.sorts && !twin.sorts.includes(`${by.column} ${by.dir}`)) layout.sort = { column: sorted.id, descending: by.dir === "desc" };

  const { align = {}, tableAlign, frozen = [], time = {} } = saved.kl ?? {};
  const named = <T>(all: Readonly<Record<string, T | undefined>>) => Object.entries(all).flatMap(([field, value]) => { const c = known.get(field); return c && value !== undefined ? [[c.id, value] as const] : []; });
  const sides = named(Object.fromEntries(Object.entries(align).map(([field, side]) => [field, SIDES[side]])));
  if (sides.length) layout.align = Object.fromEntries(sides);
  if (tableAlign) layout.aligned = SIDES[tableAlign] ?? "auto";

  const pinned = frozen.flatMap((field) => known.get(field)?.id ?? []);
  if (pinned.length) layout.pinned = pinned;
  const times = named(Object.fromEntries(Object.entries(time).map(([field, { mode = "" }]) => [field, TIMES[mode]])));
  if (times.length) {
    layout.times = Object.fromEntries(times);
    layout.timeNames = Object.fromEntries(named(Object.fromEntries(Object.entries(time).map(([field, { title }]) => [field, title]))));
  }
  return layout;
}

/** What somebody chose for this table in the classic page; null when they left it as it came. */
export function fromClassic(all: Readonly<Record<string, unknown>>, table: string): SavedLayout | null {
  const twin = TWINS[table];
  const saved = twin?.of.map((name) => all[`tabulator-${name}`]).find((x) => typeof x === "object" && x !== null);
  if (!twin || !saved) return null;
  const layout = chosen(saved, twin);
  return Object.keys(layout).length > 1 ? layout : null;
}
