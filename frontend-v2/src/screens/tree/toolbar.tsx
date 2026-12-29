import { useTranslation } from "react-i18next";
import { mountItem } from "@/actions/fetchFile";
import { appQuery } from "@/data/app";
import { hostQuery } from "@/data/host";
import { EVERY_SOURCE, folderKey, folderOf, sourcesQuery, useSourceName } from "@/data/owners";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { useIsPhone } from "@/look/layout";
import { savePrefs, usePref } from "@/state/prefs";
import { Breadcrumbs, type Crumb } from "@/ui/Breadcrumbs";
import { Help } from "@/ui/Help";
import type { MenuEntry } from "@/ui/menu/entries";
import { notifyFailure } from "@/ui/notice";
import { tableEntries } from "@/ui/table/menu";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import { MODES, openFolder, type TreeAsk, type TreeView } from "./data";
import type { TreeRow } from "./rows";
import { treeTable } from "./table";
import { useWeeks } from "./weeks";

interface Props {
  repo: string;
  ask: TreeAsk;
  /** Folders open in place, or one is opened at a time. */
  inPlace: boolean;
  /** One snapshot is looked at, rather than all of them or every source. */
  oneSnapshot: boolean;
  snapshots: readonly { id: string; start_time: string }[];
  crumbs: readonly Crumb[];
  rows: readonly TreeRow[];
  change: (change: Partial<TreeView>) => void;
}

export function TreeToolbar({ repo, ask, inPlace, oneSnapshot, snapshots, crumbs, rows, change }: Props) {
  const { t } = useTranslation(["tree", "shell"]);
  const phone = useIsPhone();
  const sourceName = useSourceName(repo);
  const { data: sources = [] } = useTabQuery(sourcesQuery(repo));
  const { data: here } = useTabQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo) });
  const { data: host } = useTabQuery(hostQuery);
  const remembered = usePref("tree_source_by_repo") as Record<string, string> | undefined;
  const weeks = useWeeks();
  const showsUp = usePref("tree_up_row") !== false;
  const every = ask.source === EVERY_SOURCE;
  const save = (prefs: Record<string, unknown>) => savePrefs(prefs).catch(notifyFailure);
  const path = <Breadcrumbs crumbs={crumbs} onOpen={(folder) => openFolder(repo, folder)} />;
  const items: ToolItem[] = [
    {
      id: "source", choice: t("source"), tip: t("source"), testId: "tree-source", value: ask.source, wide: true,
      choices: [{ id: EVERY_SOURCE, label: t("allSources") }, ...sources.toSorted((a, b) => folderKey(a).localeCompare(folderKey(b))).map((s) => ({ id: s, label: sourceName(s) }))],
      onChoose: (source) => {
        void save({ tree_source_by_repo: { ...remembered, [repo]: source } });
        change({ source, folder: "", snapshot: "" });
      },
    },
    {
      id: "view", choice: t("view.label"), value: inPlace ? "tree" : "list", beside: true, testId: "tree-view", leaves: 6,
      choices: [{ id: "list", label: t("view.list"), tip: t("view.listTip") }, { id: "tree", label: t("view.tree"), tip: t("view.treeTip") }],
      onChoose: (view) => void save({ tree_view: view }),
    },
    {
      id: "mode", choice: t("mode.label"), tip: t("mode.tip"), before: t("mode.label"), testId: "tree-mode", leaves: 8, value: ask.mode, choices: MODES.map((id) => ({ id, label: t(`mode.${id}`) })),
      onChoose: (mode) => { void save({ tree_mode: mode }); change({ mode: "", folder: "" }); },
    },
    ...(every ? [{
      id: "week", choice: t("week.label"), tip: t("week.tip"), testId: "tree-week", leaves: 7, value: ask.week,
      choices: [{ id: "", label: t("week.latest") }, ...weeks], onChoose: (week: string) => change({ week, folder: "" }),
    }] : []),
    ...(oneSnapshot && snapshots.length ? [{
      id: "snapshot", choice: t("snapshot"), tip: t("snapshot"), testId: "tree-snapshot", leaves: 7, value: ask.snapshot,
      choices: snapshots.toReversed().map((s) => ({ id: s.id, label: format.time(s.start_time).shown })), onChoose: (snapshot: string) => change({ snapshot, folder: "" }),
    }] : []),
    ...(phone ? [] : [{ id: "path", least: 13, node: path }]),
    { id: "deleted", check: t("deleted"), tip: t("deletedTip"), testId: "tree-deleted", leaves: 5, end: true, on: ask.deleted, off: oneSnapshot ? t("deletedTip") : null, set: (deleted: boolean) => change({ deleted }) },
    { id: "big", check: t("big"), tip: t("bigTip"), testId: "tree-big", leaves: 4, end: true, on: ask.big, set: (big: boolean) => change({ big }) },
    { id: "ext", field: t("apply"), label: t("extension"), tip: t("extensionTip"), hint: t("extensionHint"), testId: "tree-ext", width: "w-28", leaves: 3, end: true, value: ask.ext, set: (ext: string) => change({ ext }) },
    { id: "flat", button: t("flat"), tip: inPlace ? t("flatOff") : t("flatTip"), testId: "tree-flat", leaves: 2, end: true, on: ask.flat, off: inPlace ? t("flatOff") : null, run: () => change({ flat: !ask.flat }) },
    { id: "dedupe", button: t("dedupe"), tip: t("dedupeTip"), testId: "tree-dedupe", leaves: 1, end: true, on: ask.dedupe, run: () => void save({ tree_dedupe: !ask.dedupe }) },
    { id: "help", end: true, node: <Help docs="tree">{t("help")}</Help> },
  ];
  const { exportCsv, layout } = tableEntries(treeTable, rows, { name: t("shell:tabs.tree"), repo: here, about: ask.folder || (every ? "" : folderOf(ask.source)) });
  const menu: MenuEntry[] = [
    ...(oneSnapshot && ask.snapshot ? [{
      id: "mount-snapshot", label: t(host?.can_open ? "mountBrowse" : "mountSnapshot"), testId: "tree-mount", run: () => void mountItem({ repo, source: ask.source, path: ask.folder, folder: true, snapshot: ask.snapshot }),
    }] : []),
    { id: "up-row", label: t("upRow"), testId: "tree-up-row", checked: showsUp, run: () => void save({ tree_up_row: !showsUp }) },
    exportCsv, layout,
  ];
  return (
    <>
      <Toolbar items={items} menu={menu} label={t("toolbar")} />
      {phone && path}
    </>
  );
}
