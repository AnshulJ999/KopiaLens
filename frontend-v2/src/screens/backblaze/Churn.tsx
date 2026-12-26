import { ArrowsInLineVertical, MagnifyingGlass, Prohibit, Warning } from "@phosphor-icons/react";
import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Action } from "@/actions/action";
import { useCollapsedFolders, useKnownFolders, useVolumes, type Volumes } from "@/data/backblaze";
import { usePermissions } from "@/data/permissions";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { useDesign } from "@/look/design";
import { ruleForFolder } from "@/panels/backblaze/GenerateRule";
import { useIsPhone } from "@/look/layout";
import { savePrefs, usePref } from "@/state/prefs";
import { say } from "@/text/text";
import { notifyFailure } from "@/ui/notice";
import type { TableSpec, Tone } from "@/ui/table/columns";
import { Table } from "@/ui/table/Table";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import { ViewError } from "@/ui/ViewError";
import { driveColumn } from "./drives";
import { useTableEntries } from "./parts";
import { showInSearch } from "./places";
import { type ChurnRow, churnQuery } from "./queries";

const DEPTHS = ["1", "2", "3", "4", "5", "6", "7", "8"];
const HIGH = 3; // percent of everything added recently
const NAMED = 4;

const STATUS: Record<ChurnRow["status"], Tone> = { active: "ok", excluded: "warn", gone: "neutral" };

export function churnTable(repo: string, v: Volumes): TableSpec<ChurnRow> {
  const exclude: Action<ChurnRow> = {
    id: "bz-rule-folder", icon: Prohibit, label: () => ({ key: "backblaze:actions.ruleFolder" }), run: ([row]) => { if (row) ruleForFolder(repo, v, row.folder); },
  };
  const search: Action<ChurnRow> = {
    id: "show-in-search", icon: MagnifyingGlass, label: () => ({ key: "backblaze:actions.showInSearch" }), run: ([row]) => { if (row) showInSearch(repo, row.folder); },
  };
  return {
    id: "bz-churn", rowId: (r) => r.folder, sort: { column: "count", descending: true }, select: "one", empty: "backblaze:empty", actions: [exclude, search], copy: { path: (r) => r.folder },
    columns: [
      { id: "folder", title: "backblaze:columns.recentFolder", card: "title", grows: true, min: 17, max: 200, cell: { kind: "name", value: (r) => r.folder, folder: () => true } },
      { id: "status", title: "backblaze:columns.status", card: "note", cell: { kind: "pills", value: (r) => [{ label: say({ key: `backblaze:churn.status.${r.status}` }), tone: STATUS[r.status] }] },
        sort: { by: "value", key: (r) => r.status } },
      { id: "count", title: "backblaze:columns.newIds", tip: "backblaze:tips.newIds", card: "value", cardText: (r) => say({ key: "backblaze:churn.newIds", values: { n: format.count(r.count) } }), cell: { kind: "count", value: (r) => r.count } },
      { id: "pct", title: "backblaze:columns.recentShare", card: "note", cardText: (r) => say({ key: "backblaze:churn.share", values: { percent: format.fixed(r.pct, 1) } }), cell: { kind: "percent", value: (r) => r.pct } },
      { id: "backed_now", title: "backblaze:columns.backedNow", cell: { kind: "count", value: (r) => r.backed_now } },
      { id: "bytes_now", title: "backblaze:columns.size", cell: { kind: "size", value: (r) => r.bytes_now } },
      { id: "delta", title: "backblaze:columns.delta", tip: "backblaze:tips.delta",
        cell: { kind: "count", value: (r) => r.delta, signed: "0", tone: ({ delta }) => (!delta ? "neutral" : delta > 0 ? "danger" : "ok") } },
      driveColumn(v),
    ],
  };
}

/** Folders that take a large part of what was added lately, apart from the ones that are meant to. */
function Warnings({ rows, volumes }: { rows: readonly ChurnRow[]; volumes: Volumes }) {
  const { t } = useTranslation("backblaze");
  const isKnown = useKnownFolders(volumes);
  const line = useDesign<"box" | "line">("bzchurn", "box") === "line";
  const high = rows.filter((r) => r.status === "active" && r.pct >= HIGH && !isKnown(r.folder)).slice(0, NAMED);
  if (!high.length) return null;
  const share = (r: ChurnRow) => `${format.fixed(r.pct, 1)}%`;
  if (line) {
    const all = high.map((r) => `${r.folder} ${share(r)}`).join(" · ");
    return (
      <p role="note" data-testid="bz-churn-warning" title={all} className="flex shrink-0 items-center gap-1.5 rounded border border-warn-bd bg-warn-bg px-2 py-1 text-xs">
        <Warning size={14} className="shrink-0 text-warn" /><span className="shrink-0 font-medium text-warn">{t("churn.high")}</span><span className="truncate" translate="no">{all}</span>
      </p>
    );
  }
  return (
    <div role="note" data-testid="bz-churn-warning" className="shrink-0 rounded border border-warn-bd p-2 text-[0.75rem]">
      <p className="flex items-center gap-1 font-medium text-warn"><Warning size={14} />{t("churn.high")}</p>
      {high.map((r) => (
        <p key={r.folder} className="flex items-center gap-2"><span className="w-12 shrink-0 text-right text-warn tabular-nums">{share(r)}</span><span className="break-all" translate="no">{r.folder}</span></p>
      ))}
    </div>
  );
}

export function Churn({ repo }: { repo: string }) {
  const { t } = useTranslation(["backblaze", "shell"]);
  const volumes = useVolumes(repo);
  const may = usePermissions(repo);
  const phone = useIsPhone();
  const depth = Number(usePref("bz_churn_depth") ?? 2);
  const collapse = usePref("bz_churn_collapse") !== false;
  const canCollapse = useCollapsedFolders().length > 0;
  const [activeOnly, setActiveOnly] = useState(true);
  const [drive, setDrive] = useState("");
  const { data, error, refetch, isPlaceholderData } = useTabQuery(churnQuery(repo, { top: 200, depth, collapse }));
  const spec = useMemo(() => churnTable(repo, volumes), [repo, volumes]);
  const rows = (data?.rows ?? []).filter((r) => (!activeOnly || r.status === "active") && (!drive || r.drive === drive));
  const menu = useTableEntries(repo, spec, rows, t("shell:tabs.churn"));
  if (!data) return error ? <ViewError title={t("failed")} error={error} onRetry={() => void refetch()} /> : null;
  const save = (changed: Record<string, unknown>) => void savePrefs(changed).catch(notifyFailure);
  const items: ToolItem[] = [
    ...(phone ? [] : [{ id: "title", node: <h2 className="shrink-0 text-sm font-medium">{t("churn.title")}</h2> }]),
    { id: "depth", choice: t("depth.label"), tip: t("depth.tip"), testId: "bz-depth", leaves: 3, value: String(depth), onChoose: (id) => save({ bz_churn_depth: Number(id) }),
      choices: DEPTHS.map((id) => ({ id, label: t("depth.value", { depth: id }) })) },
    ...(canCollapse ? [{ id: "collapse", button: t("collapse.label"), icon: ArrowsInLineVertical, tip: t("collapse.tip"), on: collapse, leaves: 2, run: () => save({ bz_churn_collapse: !collapse }) }] : []),
    { id: "active", button: t(activeOnly ? "churn.activeOnly" : "churn.showingAll"), tip: t("churn.activeTip"), on: activeOnly, testId: "bz-active", leaves: 4, run: () => setActiveOnly(!activeOnly) },
    { id: "drive", choice: t("allDrives"), testId: "bz-drive", leaves: 5, value: drive, onChoose: setDrive,
      choices: [{ id: "", label: t("allDrives") }, ...volumes.drives.map((d) => ({ id: d.drive, label: d.label }))] },
    { id: "total", leaves: 1, info: t("churn.total", { n: format.count(data.total_recent) }), text: t("churn.total", { n: format.count(data.total_recent) }) },
  ];
  return (
    <section className="flex h-full flex-col gap-2">
      <Warnings rows={data.rows} volumes={volumes} />
      <Toolbar items={items} menu={menu} label={t("shell:tabs.churn")} />
      <Table spec={spec} rows={rows} may={may} waiting={isPlaceholderData} />
    </section>
  );
}
