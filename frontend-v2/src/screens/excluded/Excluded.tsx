import { ArrowsClockwise, HardDrives } from "@phosphor-icons/react";
import { useQueries } from "@tanstack/react-query";
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useView } from "@/address/view";
import { appQuery } from "@/data/app";
import { allDrives, drivesStateQuery, scanNow } from "@/data/drives";
import { usePermissions } from "@/data/permissions";
import { useFitted, useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { useDesign } from "@/look/design";
import { useIsPhone } from "@/look/layout";
import { useTabOpen } from "@/shell/tabOpen";
import { recall, remember } from "@/state/browser";
import { Breadcrumbs } from "@/ui/Breadcrumbs";
import { openSettings } from "@/panels/settings/openSettings";
import { Button } from "@/ui/Button";
import { Help } from "@/ui/Help";
import { Loading } from "@/ui/Loading";
import { inOrder } from "@/ui/table/cells";
import { useLayout } from "@/ui/table/layouts";
import { tableEntries } from "@/ui/table/menu";
import { Table } from "@/ui/table/Table";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import { ViewError } from "@/ui/ViewError";
import { crumbsOf, type DiskLookup, type Drives, drivesQuery, EXCLUDED, leaveScans, type Listing, listQuery, openLocation, reasonsQuery, type Scan, SHOWN, stopCounting, useUnfolded } from "./data";
import { ListsStatus } from "./Lists";
import { Setup } from "./setup/Setup";
import { asText, driveRow, entryRow, excludedTable, type Row, rowIdOf, shows } from "./table";
import { canUnfold, partsOf, type WhyLook } from "./why";

const EVERYTHING = "https://www.voidtools.com/downloads/";

const DiskSettings = () => { const { t } = useTranslation("excluded"); return <Button onClick={() => openSettings("diskscan")}>{t("diskSettings")}</Button>; };

/** Why nothing can be compared with the disk here, and what to do about it. */
function useAdvice({ mode, everything: { supported, installed, es_found: hasTool }, note }: DiskLookup): string {
  const { t } = useTranslation("excluded");
  if (!supported) return t("advice.scanner");
  if (mode === "off") return t("advice.off");
  if (mode !== "everything") return note || t("advice.none");
  if (!installed) return t("advice.install");
  return t(hasTool === false ? "advice.noTool" : "advice.notRunning");
}

function NoDisk({ disk }: { disk: DiskLookup }) {
  const { t } = useTranslation("excluded");
  const advice = useAdvice(disk);
  const { supported, installed } = disk.everything;
  return (
    <div data-testid="disk-help" className="flex shrink-0 flex-wrap items-center gap-3 rounded border border-bd p-3 text-sm">
      <p>{advice}</p>
      {supported && !installed && disk.mode !== "off" && <Button onClick={() => window.open(EVERYTHING, "_blank", "noopener")}>{t("getEverything")}</Button>}
      <DiskSettings />
    </div>
  );
}

/** A folder that is being counted now, with a way to stop. */
function Counting({ repo, scan: { id, path, state, files, bytes, seconds } }: { repo: string; scan: Scan }) {
  const { t } = useTranslation(["excluded", "files"]);
  const soFar = [t("files:count", { count: files, shown: format.count(files) }), format.size(bytes), format.duration(seconds)].join(" · ");
  return (
    <div data-testid="disk-scan" className="flex shrink-0 items-center gap-2 px-1 text-xs text-muted">
      <span title={path} className="truncate tabular-nums">{state === "queued" ? t("excluded:scan.waiting", { path }) : `${t("excluded:scan.counting", { path })} · ${soFar}`}</span>
      <Button look="quiet" aria-label={t("excluded:scan.stopIt", { path })} onClick={() => void stopCounting(repo, id)}>{t("excluded:scan.stop")}</Button>
    </div>
  );
}

/** "15 items · 3 GB not backed up · backed up as D:\Photos on nas · counted 2 minutes ago" */
function useLine(listed: Listing | undefined, drives: Drives | undefined, folder: string): { line: string; tip: string | undefined } {
  const { t } = useTranslation("excluded");
  if (!folder) return { line: drives?.everything_ok ? t("line.locations", { count: drives.drives.length }) : "", tip: undefined };
  if (!listed) return { line: "", tip: undefined };
  const { unreadable } = listed.notes;
  return {
    line: [
      t("line.items", { count: listed.count, shown: format.count(listed.count) }), t("line.excluded", { size: format.size(listed.total_excluded) }), ...(listed.backed_up_as ? [asText(listed.backed_up_as)] : []),
      ...(listed.counted_at ? [t("line.counted", { when: format.ago(listed.counted_at) })] : []), ...(unreadable.length ? [t("line.unreadable", { count: unreadable.length })] : []),
    ].join(" · "),
    tip: unreadable.length ? `${t("line.unreadableTip")}\n${unreadable.join("\n")}` : undefined,
  };
}

/** The rows in the order of the table's sort, each unfolded folder followed by its reasons. */
function useWithReasons(repo: string, rows: readonly Row[], columns: ReturnType<typeof excludedTable>["columns"], sort: ReturnType<typeof excludedTable>["sort"], isOn: boolean): readonly Row[] {
  const fitted = useFitted();
  const phone = useIsPhone();
  const unfolded = useUnfolded((s) => s.rows);
  const open = isOn && !phone ? rows.filter((r) => unfolded.has(rowIdOf(r)) && canUnfold(r)) : [];
  const found = useQueries({ queries: open.map((r) => fitted(reasonsQuery(repo, r.path, r.drive))) });
  if (!isOn) return rows;
  return inOrder(rows, columns, sort).flatMap((row): Row[] => {
    if (phone || !canUnfold(row)) return [row];
    const at = open.indexOf(row);
    if (at < 0) return [{ ...row, branch: "closed" }];
    const { data, isError } = found[at] ?? {};
    return data ? [{ ...row, branch: "open" }, ...partsOf(row, data)] : [{ ...row, branch: isError ? "closed" : "loading" }];
  });
}

/** The tab, or the page that sets up its lists: by itself until somebody has done that or put it off. */
export function Excluded({ repo }: { repo: string }) {
  const [{ page }, change] = useView(repo, "excluded", EXCLUDED);
  const { data: state, error } = useTabQuery(drivesStateQuery);
  const [isLater, setIsLater] = useState(() => recall("kl-drives-later", "") !== "");
  if (!state && !error) return <Loading />;
  if (state?.available && !state.locked && (page === "setup" || (!state.set_up && !isLater))) {
    const later = () => { remember("kl-drives-later", "yes"); setIsLater(true); change({ page: "" }); };
    return <Setup state={state} onDone={() => change({ page: "" }, true)} onLater={later} />;
  }
  return <Comparison repo={repo} />;
}

/** What is on the disks but in no backup, folder by folder, against every repository. */
function Comparison({ repo }: { repo: string }) {
  const { t } = useTranslation(["excluded", "shell", "drives"]);
  const phone = useIsPhone();
  const may = usePermissions(repo);
  const [view, change] = useView(repo, "excluded", EXCLUDED);
  const { folder, drive } = view;
  const show = SHOWN.find((s) => s === view.show) ?? "excluded";
  const { data: opened } = useTabQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo) });
  const top = useTabQuery(drivesQuery(repo));
  const listed = useTabQuery({ ...listQuery(repo, folder, drive), enabled: folder !== "" });
  const { data: state } = useTabQuery(drivesStateQuery);
  const lists = !!state?.set_up;
  const scanning = top.data?.disk_lookup.provider === "scan";
  const open = useTabOpen();
  useEffect(() => (open && scanning ? leaveScans : undefined), [open, scanning]);
  const drives = folder === "";
  const look = useDesign<WhyLook>("why", "rule");
  const late = useDesign<"status" | "figures">("whyplace", "status") === "figures";
  const spec = useMemo(() => excludedTable({ repo, drives, scanning, lists, look, late }), [repo, drives, scanning, lists, look, late]);
  const [{ sort = spec.sort }] = useLayout(spec.id);
  const { line, tip } = useLine(listed.data, top.data, folder);
  const asked = drives ? top : listed;
  const answer = drives ? undefined : listed.data;
  const all = drives ? (top.data?.drives ?? []).map(driveRow) : (answer?.items ?? []).map(entryRow(answer?.folder ?? folder, answer?.backed_up_as ?? null, drive, answer?.computer ?? null));
  const rows = all.filter((row) => shows(show, row));
  const shown = useWithReasons(repo, rows, spec.columns, sort, lists);
  if (asked.error && !asked.data) return <ViewError title={t("excluded:failed")} error={asked.error} onRetry={() => void asked.refetch()} />;
  const disk = top.data?.disk_lookup;
  const scans = drives ? disk?.scans ?? [] : answer?.scans ?? [];
  // Until it is known, the table waits for its rows like any other.
  const canRead = top.data?.everything_ok ?? true;
  const path = <Breadcrumbs crumbs={[{ id: "", label: t("excluded:locations") }, ...crumbsOf(top.data?.drives ?? [], folder, drive)]} onOpen={(to) => openLocation(repo, to, drive)} />;
  // The drive that is open, or all of them.
  const here = answer?.drive;
  const mayScan = lists && (here !== undefined || (drives && !!state && allDrives(state).some((d) => d.on)));
  const items: ToolItem[] = [
    { id: "show", choice: t("excluded:show.label"), beside: true, testId: "excluded-show", leaves: 2, value: show, choices: SHOWN.map((id) => ({ id, label: t(`excluded:show.${id}`) })), onChoose: (next) => change({ show: next }) },
    ...(phone ? [] : [{ id: "path", least: 13, node: path }]),
    { id: "line", end: true, leaves: 1, tip, text: line, info: line },
    ...(mayScan ? [{ id: "scan", end: true, leaves: 3, button: t("drives:scan"), icon: ArrowsClockwise, tip: t("drives:scanTip"), testId: "scan-now", run: () => void scanNow(here ? [here] : []) }] : []),
    ...(state?.available ? [{ id: "drives", end: true, leaves: 4, button: t(lists ? "drives:title.later" : "drives:setUp"), icon: HardDrives, testId: "drives-setup-open", run: () => change({ page: "setup" }, true) }] : []),
    { id: "help", end: true, node: <Help docs="excluded">{t("excluded:help")}</Help> },
  ];
  const { exportCsv, layout } = tableEntries(spec, rows, { name: t("shell:tabs.excluded"), repo: opened, about: folder, as: "excluded" });
  return (
    <section className="flex h-full flex-col gap-2">
      <Toolbar items={items} menu={canRead ? [exportCsv, layout] : []} label={t("shell:tabs.excluded")} />
      {phone && path}
      {lists && state && <ListsStatus state={state} without={answer?.without ?? top.data?.without ?? []} />}
      {answer?.gone && <p className="shrink-0 px-1 text-sm">{t("drives:gone")}</p>}
      {answer?.is_repository && <p data-testid="in-repository" className="shrink-0 px-1 text-sm">{t("excluded:inRepository")}</p>}
      {!canRead && disk && <NoDisk disk={disk} />}
      {answer?.not_indexed && <div data-testid="not-indexed" className="flex shrink-0 flex-wrap items-center gap-3 rounded border border-bd p-3 text-sm"><p>{t("excluded:notIndexed")}</p><DiskSettings /></div>}
      {scans.map((scan) => <Counting key={scan.id} repo={repo} scan={scan} />)}
      {canRead && <Table spec={spec} rows={shown} may={may} about={folder} waiting={asked.isPlaceholderData || asked.isPending} />}
    </section>
  );
}
