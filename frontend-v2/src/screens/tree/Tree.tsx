import { useQueries } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useView } from "@/address/view";
import { indexStatusQuery } from "@/data/indexStatus";
import { EVERY_SOURCE, folderOf, sourcesQuery } from "@/data/owners";
import { usePermissions } from "@/data/permissions";
import { useFitted, useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { nameOf, parentOf, trail, withoutEnd } from "@/format/paths";

import { usePref } from "@/state/prefs";
import { useLayout } from "@/ui/table/layouts";
import { SelectionBar } from "@/ui/table/SelectionBar";
import { Table } from "@/ui/table/Table";
import { ViewError } from "@/ui/ViewError";
import { type Mode, MODES, NONE, openFolder, snapshotsQuery, TREE, type TreeAsk, treeQuery, useOpened } from "./data";
import { useExtras, useFolderVersions } from "./extras";
import { rowsOf, type TreeRow, upRow } from "./rows";
import { treeTable } from "./table";
import { TreeToolbar } from "./toolbar";

/** Whether every folder between `path` and the one that is listed is open too, so its rows show. */
function isInView(path: string, listed: string, opened: ReadonlySet<string>): boolean {
  const top = withoutEnd(listed);
  let at = parentOf(path);
  for (; at !== null && at !== top; at = parentOf(at)) if (!opened.has(at)) return false;
  return at === top || (at === null && listed === "");
}

/** Which backup, snapshot and folder Tree shows, from its address and what was chosen before. */
function useAsk(repo: string) {
  const [view, change] = useView(repo, "tree", TREE);
  const { data: sources } = useTabQuery(sourcesQuery(repo));
  const saved = (usePref("tree_source_by_repo") as Record<string, string> | undefined)?.[repo] ?? "";
  const mode = [view.mode, usePref("tree_mode")].find((m): m is Mode => MODES.includes(m as Mode)) ?? "full";
  const inPlace = usePref("tree_view") === "tree";
  const dedupe = usePref("tree_dedupe") === true;
  const known = (s: string) => s === EVERY_SOURCE || !!sources?.includes(s);
  const source = [view.source, saved].find((s) => s && known(s)) ?? sources?.[0] ?? "";
  const every = source === EVERY_SOURCE;
  const oneSnapshot = !every && mode !== "all";
  const { data: snapshots = [], isPending } = useTabQuery({ ...snapshotsQuery(repo, source), enabled: oneSnapshot && source !== "" });
  const snapshot = oneSnapshot ? (snapshots.find((s) => s.id === view.snapshot) ?? snapshots.at(-1))?.id ?? "" : "";
  const top = every ? "" : folderOf(source);
  const folder = view.folder && view.folder.toLowerCase().startsWith(withoutEnd(top).toLowerCase()) ? view.folder : top;
  const ask: TreeAsk = { source, snapshot, folder, mode, week: every ? view.week : "", dedupe, deleted: view.deleted, big: view.big, ext: view.ext, flat: view.flat && !inPlace };
  return { ask, change, top, inPlace, oneSnapshot, snapshots, ready: source !== "" && (!oneSnapshot || snapshot !== ""), noSnapshots: oneSnapshot && !isPending && !snapshots.length };
}

export function Tree({ repo }: { repo: string }) {
  const { t } = useTranslation("tree");
  const { ask, change, top, inPlace, oneSnapshot, snapshots, ready, noSnapshots } = useAsk(repo);
  const { data, error, isPlaceholderData, isFetching, refetch } = useTabQuery({ ...treeQuery(repo, ask), enabled: ready });
  const { data: indexed } = useTabQuery({ ...indexStatusQuery(repo), select: (s) => (s.indexed_snapshots ?? 0) > 0 });
  const [{ sort = treeTable.sort }] = useLayout("tree");
  const may = usePermissions(repo);

  const tree = `${repo}|${ask.source}`;
  const opened = useOpened((all) => all[tree]) ?? NONE;
  const inView = inPlace ? [...opened].filter((path) => isInView(path, ask.folder, opened)) : [];
  const fitted = useFitted();
  const under = useQueries({ queries: inView.map((path) => fitted(treeQuery(repo, { ...ask, folder: path }))) });
  const levels = new Map(inView.map((path, i) => [path, {
    children: under[i]?.isPlaceholderData ? undefined : under[i]?.data?.children, failed: !!under[i]?.isError, retry: () => void under[i]?.refetch(),
  }] as const));

  const merged = ask.source === EVERY_SOURCE;
  const { extrasOf, onVisible } = useExtras(repo, merged ? null : ask.source);
  const versions = useFolderVersions<TreeRow>(repo, ({ item }) => (item.folder ? item.path : null));
  const about = JSON.stringify(ask);
  const [more, setMore] = useState<{ about: string; shown: Record<string, number> }>({ about, shown: {} });
  const shown = more.about === about ? more.shown : {};
  const [picked, setPicked] = useState<TreeRow[]>([]);
  const [cleared, setCleared] = useState(0);

  const steps = trail(ask.folder, top);
  const crumbs = [{ id: top, label: top ? withoutEnd(top) : t("allSources") }, ...steps.map((path) => ({ id: path, label: parentOf(path) === null ? withoutEnd(path) : nameOf(path) }))];
  const above = usePref("tree_up_row") === false ? undefined : crumbs.at(-2);
  const build = {
    repo, tree, source: merged ? null : ask.source, snapshot: ask.mode === "full" && oneSnapshot ? ask.snapshot : null, columns: treeTable.columns, sort,
    opened: inPlace ? opened : null, levels, shown, showMore: (folder: string, count: number) => setMore({ about, shown: { ...shown, [folder]: count } }),
    extrasOf, versionsOf: (path: string) => versions.values[path],
    words: { more: (next: number, left: number) => t("more", { next: format.count(next), left: format.count(left) }), failed: t("cantOpen"), empty: t("emptyFolder") },
  };
  const children = data?.children;
  const rows = children ? [...(above ? [upRow(build, t("upTo", { folder: above.label }), () => openFolder(repo, above.id))] : []), ...rowsOf(build, ask.folder, children)] : [];
  if (error && !data) return <ViewError title={t("failed")} error={error} onRetry={() => void refetch()} />;
  return (
    <section className="relative flex h-full flex-col gap-2">
      <TreeToolbar repo={repo} ask={ask} inPlace={inPlace} oneSnapshot={oneSnapshot} snapshots={snapshots} crumbs={crumbs} rows={rows} change={change} />
      <Table spec={treeTable} rows={rows} may={may} about={about} onSelect={setPicked} cleared={cleared} waiting={isPlaceholderData || (isFetching && !data)}
        onVisible={(seen) => { onVisible(seen); versions.onVisible(seen); }}
        empty={noSnapshots ? t("noSnapshots") : indexed === false ? t("notIndexed") : t(ask.deleted || ask.big || ask.ext ? "noMatch" : "empty")} />
      <SelectionBar rows={picked} actions={treeTable.actions} may={may} onClear={() => setCleared((n) => n + 1)} />
    </section>
  );
}
