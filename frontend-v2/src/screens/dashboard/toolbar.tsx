import { ArrowClockwise } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { pauseAll, pauseChoices } from "@/actions/backups";
import { appQuery } from "@/data/app";
import { type RepoEngine, engineQuery, resumeBackups } from "@/data/engine";
import type { OwnerFilter } from "@/data/owners";
import { writeModeQuery } from "@/data/permissions";
import * as format from "@/format/format";
import { showCommand } from "@/panels/command/CommandPanel";
import { NewSnapshot } from "@/panels/source/NewSnapshot";
import { savePrefs } from "@/state/prefs";
import { say } from "@/text/text";
import { Help } from "@/ui/Help";
import type { MenuEntry } from "@/ui/menu/entries";
import { notify, notifyFailure } from "@/ui/notice";
import { showPanel } from "@/ui/panel/open";
import { tableEntries } from "@/ui/table/menu";
import type { TableSpec } from "@/ui/table/columns";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import type { SourceRow } from "./rows";

const APPS = ["kopiaui", "blinkdisk", "kopia", "kopialens", "none"] as const;
const TWO_DAYS = 2 * 86_400_000;

/** Who makes this repository's backups and how that is going, in one line. */
function useBackupsLine(repo: string) {
  const { t } = useTranslation(["backups", "actions"]);
  const { data: modes } = useQuery(writeModeQuery);
  const { data: engine, dataUpdatedAt } = useQuery({ ...engineQuery, select: (s) => s.repos.find((r) => r.repo === repo) });
  if (!engine) return null;
  const app = (id: string) => { const known = APPS.find((a) => a === id); return known ? t(`app.${known}`) : id; };
  const seen = engine.evidence ?? {};
  const words = ({ choice, state, until_restart, next }: RepoEngine): string => {
    if (choice === "kopialens") {
      if (until_restart) return t("line.takesOver");
      switch (state) {
        case "running": return next ? t("line.hereNext", { when: format.time(next, true).shown }) : t("line.here");
        case "starting": return t("line.starting");
        case "paused": return t("line.paused");
        case "blocked": return t("line.blocked", { app: app(engine.engine) });
        case "failed": return t("line.failed");
        case "write_mode": return t("line.writeMode", { mode: t(`actions:level.${modes?.repos[repo]?.mode ?? "full"}`) });
        default: return t("line.here");
      }
    }
    if (engine.engine !== "none") return t("line.app", { app: app(engine.engine) });
    if (!seen.known) return t("line.checking");
    if (!seen.last_snapshot) return t("line.none");
    if (!seen.overdue && dataUpdatedAt - format.toDate(seen.last_snapshot).getTime() < TWO_DAYS) return t("line.elsewhere");
    return t("line.last", { when: format.ago(seen.last_snapshot) });
  };
  const late = engine.choice !== "kopialens" && engine.engine === "none" && !!seen.overdue;
  const when = seen.last_snapshot && format.ago(seen.last_snapshot);
  const tip = engine.choice === "kopialens" || !when ? t("line.tip")
    : [seen.by ? t("line.lastTipFrom", { when, owner: seen.by }) : t("line.lastTip", { when }), ...(late ? [t("line.lateTip")] : [])].join(". ");
  const broken = engine.choice === "kopialens" && ["blocked", "failed"].includes(engine.state) && !engine.until_restart;
  const tone = broken ? "danger" as const : engine.until_restart || engine.state === "paused" || engine.state === "write_mode" || late ? "warn" as const : undefined;
  return { text: words(engine), tip, tone };
}

interface Props {
  repo: string;
  spec: TableSpec<SourceRow>;
  rows: readonly SourceRow[];
  total: number;
  owners: OwnerFilter;
  pageSize: string;
  refreshing: boolean;
  onRefresh: () => void;
}

const PAGE_SIZES = ["all", "25", "50", "100"];

export function DashboardToolbar({ repo, spec, rows, total, owners, pageSize, refreshing, onRefresh }: Props) {
  const { t } = useTranslation(["dashboard", "sources", "backups", "table", "shell"]);
  const { data: here } = useQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo) });
  const { data: allPaused = false } = useQuery({ ...engineQuery, select: (s) => !!s.pause?.on });
  const line = useBackupsLine(repo);
  const demo = !!here?.demo;
  const pauses: MenuEntry[] = allPaused
    ? [{ id: "resume-all", label: t("backups:pause.resumeAll"), run: () => void resumeBackups(null).then(() => notify(t("shell:chip.backupsResumed")), notifyFailure) }]
    : [{ heading: t("backups:pause.allHeading") }, ...pauseChoices.map(({ id, label }) => ({ id, label: say(label), run: () => void pauseAll(id) }))];
  const items: ToolItem[] = [
    ...(demo ? [] : [{ id: "new", button: t("sources:new.open"), testId: "new-snapshot", leaves: 4, run: () => showPanel((close) => <NewSnapshot repo={repo} onClose={close} />) }]),
    ...(demo || !line ? [] : [{ id: "backups", menu: line.text, tip: line.tip, tone: line.tone, testId: "backups-chip", leaves: 2, entries: pauses }]),
    ...(owners.offered ? [{
      id: "owner", choice: t("owners.label"), tip: t("owners.label"), testId: "owner-filter", leaves: 3, value: owners.value, onChoose: owners.choose,
      choices: [{ id: "all", label: t("owners.all") }, { id: "me", label: owners.mine ? t("owners.mine", { owner: owners.mine }) : t("owners.me") }, ...owners.others.map((o) => ({ id: o, label: o }))],
    }] : []),
    { id: "total", end: true, tip: t("holdsTip"), leaves: 1, text: `${t("holds")} ${format.size(total)}`, info: <>{t("holds")} <b className="font-medium text-fg">{format.size(total)}</b></> },
    { id: "help", end: true, node: <Help>{t("help")}</Help> },
    { id: "refresh", end: true, button: t("refreshLabel"), iconOnly: true, icon: ArrowClockwise, tip: t("refresh"), busy: refreshing, testId: "dashboard-refresh", run: onRefresh },
  ];
  const { exportCsv, layout } = tableEntries(spec, rows, { name: t("shell:tabs.dashboard"), repo: here });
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
