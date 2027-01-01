import { ArrowClockwise } from "@phosphor-icons/react";
import { useTranslation } from "react-i18next";
import { pauseAll, pauseChoices } from "@/actions/backups";
import { useBackupsLine } from "@/actions/backupsLine";
import { appQuery } from "@/data/app";
import { engineQuery, resumeBackups } from "@/data/engine";
import type { OwnerFilter } from "@/data/owners";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { useIsPhone } from "@/look/layout";
import { showCommand } from "@/panels/command/CommandPanel";
import { showWhoRuns } from "@/panels/repository/WhoRuns";
import { openNewBackup, useNewBackupName } from "@/screens/newbackup/open";
import { savePrefs } from "@/state/prefs";
import { say } from "@/text/text";
import { Help } from "@/ui/Help";
import type { MenuEntry } from "@/ui/menu/entries";
import { notify, notifyFailure } from "@/ui/notice";
import { tableEntries } from "@/ui/table/menu";
import type { TableSpec } from "@/ui/table/columns";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import type { SourceRow, SourcesView } from "./rows";

interface Props {
  repo: string;
  view: SourcesView;
  spec: TableSpec<SourceRow>;
  rows: readonly SourceRow[];
  total: number;
  owners: OwnerFilter;
  pageSize: string;
  refreshing: boolean;
  onRefresh: () => void;
}

const PAGE_SIZES = ["all", "25", "50", "100"];
const VIEWS = ["simple", "advanced"] as const;

export function DashboardToolbar({ repo, view, spec, rows, total, owners, pageSize, refreshing, onRefresh }: Props) {
  const { t } = useTranslation(["dashboard", "sources", "backups", "table", "shell", "newbackup"]);
  const newBackup = useNewBackupName();
  const phone = useIsPhone();
  const { data: here } = useTabQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo) });
  const { data: allPaused = false } = useTabQuery({ ...engineQuery, select: (s) => !!s.pause?.on });
  const { data: runsNone = false } = useTabQuery({ ...engineQuery, select: (s) => !s.repos.some((r) => r.choice === "kopialens") });
  const line = useBackupsLine(repo);
  const demo = !!here?.demo;
  const pauses: MenuEntry[] = allPaused
    ? [{ id: "resume-all", label: t("backups:pause.resumeAll"), run: () => void resumeBackups(null).then(() => notify(t("shell:chip.backupsResumed")), notifyFailure) }]
    : [{ heading: t(runsNone ? "backups:pause.runsNone" : "backups:pause.allHeading") }, ...pauseChoices.map(({ id, label }) => ({ id, label: say(label), off: runsNone ? t("backups:pause.runsNone") : null, run: () => void pauseAll(id) }))];
  const items: ToolItem[] = [
    ...(demo ? [] : [{ id: "new", button: t(newBackup), testId: "new-snapshot", leaves: 4, run: () => openNewBackup(repo) }]),
    ...(demo || !line ? [] : [{ id: "backups", menu: line.text, tip: line.tip, tone: line.tone, testId: "backups-chip", leaves: 2, entries: [{ id: "who-runs", label: t("backups:whoRuns"), testId: "who-runs", run: () => showWhoRuns(repo) }, "line" as const, ...pauses] }]),
    ...(owners.offered ? [{
      id: "owner", choice: t("owners.label"), tip: t("owners.label"), testId: "owner-filter", leaves: 3, value: owners.value, onChoose: owners.choose,
      choices: [{ id: "all", label: t("owners.all") }, { id: "me", label: owners.mine ? t("owners.mine", { owner: owners.mine }) : t("owners.me") }, ...owners.others.map((o) => ({ id: o, label: o }))],
    }] : []),
    // A phone shows cards, which have no columns
    ...(phone ? [] : [{
      id: "view", end: true, choice: t("view.label"), tip: t("view.tip"), beside: true, testId: "sources-view", leaves: 1.5, value: view, choices: VIEWS.map((id) => ({ id, label: t(`view.${id}`) })),
      onChoose: (next: string) => void savePrefs({ sources_view: next }).catch(notifyFailure),
    }]),
    { id: "total", end: true, tip: t("holdsTip"), leaves: 1, text: `${t("holds")} ${format.size(total)}`, info: <>{t("holds")} <b className="font-medium text-fg">{format.size(total)}</b></> },
    { id: "help", end: true, node: <Help docs="sources">{t("help")}</Help> },
    { id: "refresh", end: true, button: t("refreshLabel"), iconOnly: true, icon: ArrowClockwise, tip: t("refresh"), busy: refreshing, testId: "dashboard-refresh", run: onRefresh },
  ];
  const { exportCsv, layout } = tableEntries(spec, rows, { name: t("view.named", { view: t(`view.${view}`) }), repo: here, as: "dashboard" });
  const menu: MenuEntry[] = [
    exportCsv,
    { id: "command", label: t("sources:command.open"), run: () => void showCommand(repo, "sources") },
    "line",
    { heading: t("table:rowsPerPage") },
    ...PAGE_SIZES.map((id) => ({ id: `page-${id}`, label: id === "all" ? t("table:allRows") : id, checked: id === pageSize, run: () => void savePrefs({ dashboard_page_size: id }).catch(notifyFailure) })),
    "line",
    layout,
  ];
  return <Toolbar items={items} menu={menu} label={t("toolbar")} />;
}
