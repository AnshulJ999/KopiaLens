import { keepPreviousData } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { PickedSnapshot } from "@/actions/snapshots";
import { appQuery, repoKind } from "@/data/app";
import { EVERY_SOURCE, folderOf, useSourceName } from "@/data/owners";
import { usePermissions } from "@/data/permissions";
import { usePicks } from "@/data/picks";
import { analysisQuery, analyze, snapshotListQuery } from "@/data/snapshots";
import { useTabQuery } from "@/data/tabQuery";
import { useIsPhone } from "@/look/layout";
import { useRetentionChips } from "@/look/retention";
import { showCommand } from "@/panels/command/CommandPanel";
import { showDeleteSnapshots } from "@/panels/snapshots/DeleteSnapshots";
import { Help } from "@/ui/Help";
import type { MenuEntry } from "@/ui/menu/entries";
import { Pill } from "@/ui/panel/parts";
import { tableEntries } from "@/ui/table/menu";
import { Table } from "@/ui/table/Table";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import { ViewError } from "@/ui/ViewError";
import { useOwnerItem, useSourceChoices } from "./parts";

import { usePlace } from "./place";
import { Simulate } from "./Simulate";
import { snapshotsTable } from "./table";

/** The server works churn and reclaimable space out with every answer, so there is nothing to start. Off instead of gone while that is new. */
const SHOWS_ANALYZE: boolean = false;

/** The snapshots tab: the list, or trying a retention policy on it. */
export function Snapshots({ repo }: { repo: string }) {
  const place = usePlace(repo);
  return place.simulating ? <Simulate repo={repo} place={place} /> : <List repo={repo} place={place} />;
}

function List({ repo, place: { source, every, sources, owners, choose, show } }: { repo: string; place: ReturnType<typeof usePlace> }) {
  const { t } = useTranslation(["snapshots", "shell", "sources"]);
  const phone = useIsPhone();
  const may = usePermissions(repo);
  const sourceName = useSourceName(repo);
  const { chips, style } = useRetentionChips();
  const { data: here } = useTabQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo) });
  const server = !!here && repoKind(here) === "server";
  const demo = !!here?.demo;
  const { data, error, isPlaceholderData, isPending, refetch } = useTabQuery({ ...snapshotListQuery(repo, source), placeholderData: keepPreviousData });
  const { data: whole } = useTabQuery({ ...analysisQuery(repo), enabled: !server });
  const pick = usePicks((all) => all[repo]);
  const [picked, setPicked] = useState<PickedSnapshot[]>([]);
  const owner = owners.value === "all" ? null : owners.value === "me" ? owners.mine : owners.value;
  const spec = useMemo(() => snapshotsTable({ repo, source, owner, server, demo, phone, chips }), [repo, source, owner, server, demo, phone, chips]);
  const ownerItem = useOwnerItem(owners);
  const choices = useSourceChoices(repo, sources);
  if (error && !data) return <ViewError title={t("failed")} error={error} onRetry={() => void refetch()} />;

  const rows = (data?.snapshots ?? []).filter((r) => !every || owners.matches(r.source)).map((r): PickedSnapshot => ({ ...r, repo, sourceName: sourceName(r.source) }));
  const analyzing = !!data?.analyzing || !!whole?.analyzing_all;
  const isOld = !!data?.analyzed && !data.analysis_fresh;
  const old = <Pill tone="warn" tip={t("old.tip")}>{t("old.label")}</Pill>;
  const items: ToolItem[] = [
    ...ownerItem,
    { id: "source", choice: t("source"), tip: t("source"), testId: "snapshots-source", wide: true, value: source, choices, onChoose: choose },
    ...(server ? [] : [
      ...(SHOWS_ANALYZE ? [{ id: "analyze", button: t(analyzing ? "analyzing" : "analyze"), tip: t(every ? "analyzeAllTip" : "analyzeTip"), off: analyzing ? t("analyzingTip") : null, testId: "analyze", leaves: 4, run: () => void analyze(repo, source) }] : []),
      { id: "simulate", button: t("simulate"), tip: t("simulateTip"), testId: "open-simulate", leaves: 2, run: () => show("simulate") },
      ...(isOld ? [{ id: "old", info: old, text: t("old.label"), tip: t("old.tip"), leaves: 1 }] : []),
      // Cards can't be picked several at a time; each has Delete in its own menu.
      ...(phone ? [] : [{ id: "delete", end: true, button: t("deletePicked", { count: Math.max(1, picked.length) }), look: "danger-line" as const, off: picked.length ? null : t("pickFirst"), testId: "delete-picked", leaves: 5, run: () => showDeleteSnapshots(picked) }]),
    ]),
    { id: "help", end: true, node: <Help docs="snapshots">{t(server ? "helpServer" : "help")}</Help> },
  ];
  const { exportCsv, layout } = tableEntries(spec, rows, { name: t("shell:tabs.snapshots"), repo: here, about: every ? "" : folderOf(source), as: "snapshots" });
  const menu: MenuEntry[] = [
    exportCsv, layout,
    ...(server ? [] : [{ id: "command", label: t("sources:command.open"), run: () => void showCommand(repo, "snapshots", source) }]),
    ...(server || every || !SHOWS_ANALYZE ? [] : [{ id: "analyze-all", label: t("analyzeAll"), off: analyzing ? t("analyzingTip") : null, run: () => void analyze(repo, EVERY_SOURCE) }]),
  ];
  return (
    <section className="flex h-full flex-col gap-2" style={style}>
      <Toolbar items={items} menu={menu} label={t("toolbar")} />
      <Table spec={spec} rows={rows} may={may} about={source} onSelect={setPicked} pick={pick} waiting={isPlaceholderData || isPending} />
    </section>
  );
}
