import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { ApiError } from "@/api/client";
import { useView } from "@/address/view";
import { appQuery } from "@/data/app";
import { drivesStateQuery } from "@/data/drives";
import { usePermissions } from "@/data/permissions";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { withoutEnd } from "@/format/paths";
import { useIsPhone } from "@/look/layout";
import { Breadcrumbs } from "@/ui/Breadcrumbs";
import { Button } from "@/ui/Button";
import { Help } from "@/ui/Help";
import { tableEntries } from "@/ui/table/menu";
import { Table } from "@/ui/table/Table";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import { ViewError } from "@/ui/ViewError";
import { crumbsOf, drivesQuery, EXCLUDED, openLocation } from "./data";
import { Timeline, useDays, useDriveTools } from "./DayTools";
import { asItWas, differencesQuery, onDrive, thenQuery } from "./days";
import { thenRows, thenTable } from "./thenTable";

/** A folder of a drive as it was on an earlier day, beside how it is now or was on another day. */
export function Earlier({ repo }: { repo: string }) {
  const { t } = useTranslation(["excluded", "shell", "files"]);
  const phone = useIsPhone();
  const may = usePermissions(repo);
  const [{ folder, drive, day, to, only }, change] = useView(repo, "excluded", EXCLUDED);
  const { data: opened } = useTabQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo) });
  const { data: state } = useTabQuery(drivesStateQuery);
  const { data: top } = useTabQuery(drivesQuery(repo));
  const on = useMemo(() => (state ? onDrive(state, folder, drive) : null), [state, folder, drive]);
  const go = (next: number, other = 0) => change({ day: next, to: other, ...(!next && { only: "" }) }, true);
  const { days, tools, timeline } = useDays(repo, on, day, go);
  const driveTools = useDriveTools(state, on?.id, false, () => change({ page: "setup" }, true));
  const [id, way] = [on?.id ?? "", on?.way ?? ""];
  const then = useTabQuery({ ...thenQuery(repo, id, day, way), enabled: on !== null });
  const differences = useTabQuery({ ...differencesQuery(repo, id, day, to, way), enabled: on !== null });
  const onlyChanged = only === "changed";
  const spec = useMemo(() => thenTable({ repo, drive, comparing: to !== 0 }), [repo, drive, to]);
  const rows = thenRows(folder, then.data, differences.data, onlyChanged);
  // The folder came later than that day, or the day itself has been thinned out.
  const isMissing = then.error instanceof ApiError && then.error.status === 404;
  if (then.error && !then.data && !isMissing) return <ViewError title={t("excluded:failed")} error={then.error} onRetry={() => void then.refetch()} />;

  const name = on ? withoutEnd(on.path) || on.path : folder;
  const [shown, other] = [days.find((d) => d.number === day), days.find((d) => d.number === to)];
  const line = then.data && !isMissing ? [t("excluded:line.items", { count: then.data.count, shown: format.count(then.data.count) }), t("files:count", { count: then.data.files, shown: format.count(then.data.files) }), format.size(then.data.bytes)].join(" · ") : "";
  const path = <Breadcrumbs crumbs={[{ id: "", label: t("excluded:locations") }, ...crumbsOf(top?.drives ?? [], folder, drive)]} onOpen={(next) => openLocation(repo, next, drive, next !== "")} />;
  const items: ToolItem[] = [
    { id: "show", choice: t("excluded:show.label"), beside: true, testId: "then-show", leaves: 2, value: onlyChanged ? "changed" : "all", choices: [{ id: "all", label: t("excluded:show.all") }, { id: "changed", label: t("excluded:then.onlyChanged") }], onChoose: (next) => change({ only: next === "changed" ? next : "" }) },
    ...(phone ? [] : [{ id: "path", least: 13, node: path }]),
    { id: "line", end: true, leaves: 1, text: line, info: line },
    ...tools,
    ...driveTools,
    { id: "help", end: true, node: <Help docs="excluded">{t("excluded:then.help")}</Help> },
  ];
  const { exportCsv, layout } = tableEntries(spec, rows, { name: t("shell:tabs.excluded"), repo: opened, about: folder, as: "excluded-then" });
  return (
    <section className="flex h-full flex-col gap-2">
      <Toolbar items={items} menu={[exportCsv, layout]} label={t("shell:tabs.excluded")} />
      {phone && path}
      {timeline && <Timeline days={days} open={day} go={go} />}
      <div data-testid="then" role="note" className="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-1.5 rounded border border-accent-bd bg-accent-bg px-2.5 py-1.5 text-sm">
        <p className="min-w-40 flex-1"><b className="font-medium">{shown ? asItWas(name, shown) : name}</b>{other && ` · ${t("excluded:then.with", { when: format.dayTime(other.at) })}`}</p>
        <Button data-testid="back-to-now" onClick={() => go(0)}>{t("excluded:then.back")}</Button>
      </div>
      {isMissing && <p className="shrink-0 px-1 text-sm">{then.error?.message}</p>}
      {!isMissing && differences.data?.is === false && <p className="shrink-0 px-1 text-sm">{t(to ? "excluded:then.goneLater" : "excluded:then.goneNow")}</p>}
      {!isMissing && then.data?.names_kept === false && <p className="shrink-0 px-1 text-sm">{t("excluded:then.sumOnly", { files: format.count(then.data.files), size: format.size(then.data.bytes) })}</p>}
      {!isMissing && differences.error && <p role="alert" className="shrink-0 px-1 text-sm text-danger">{t("excluded:then.failed", { reason: differences.error.message })}</p>}
      {!isMissing && <Table spec={spec} rows={rows} may={may} about={folder} waiting={then.isPlaceholderData || then.isPending || (onlyChanged && differences.isPending)} />}
    </section>
  );
}
