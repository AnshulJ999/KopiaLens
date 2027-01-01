import { useEffect, useEffectEvent, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useView } from "@/address/view";
import { appUrl } from "@/boot";
import { appQuery } from "@/data/app";
import { indexStatusQuery } from "@/data/indexStatus";
import { sourcesQuery, useSourceName } from "@/data/owners";
import { usePermissions } from "@/data/permissions";
import { shortNameNow, useRepoLabel } from "@/data/repoNames";
import { useTabQuery } from "@/data/tabQuery";
import { exportName } from "@/format/exportName";
import * as format from "@/format/format";
import { showDeleteFolder } from "@/panels/remove/DeleteFolder";
import { useTabOpen } from "@/shell/tabOpen";
import { savePrefs, usePref } from "@/state/prefs";
import { Button } from "@/ui/Button";
import { Help } from "@/ui/Help";
import type { MenuEntry } from "@/ui/menu/entries";
import { notifyFailure, notifyWarning } from "@/ui/notice";
import { LateInput } from "@/ui/parts";
import type { Sort } from "@/ui/table/columns";
import { tableEntries } from "@/ui/table/menu";
import { Pager, TableLine } from "@/ui/table/Pager";
import { SelectionBar } from "@/ui/table/SelectionBar";
import { Table } from "@/ui/table/Table";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import { ViewError } from "@/ui/ViewError";
import { type Ask, EVERY_REPO, filterQuery, FOLDER_MODES, type FolderMode, foldersQuery, type Kind, KINDS, type Page, SEARCH, type SearchView, searchQuery, type TypedFor } from "./data";
import { FolderChoices } from "./FolderChoices";
import { FilterChips, FilterCount, MoreFilters, useFilterChips } from "./MoreFilters";
import { OldVersions } from "./OldVersions";
import { bySource, type FolderRow, type SearchRow, useFolderRows, useRows } from "./rows";
import { useSavedSearches, useWordChoice, useWords } from "./saved";
import { inStep, type InStep } from "./step";
import { filesTable, foldersTable } from "./tables";

const SIZES = ["100", "500", "1000", "5000", "Infinite"];
const ALL_AT_ONCE = 100_000;
/** Up to this many files, everything that was found can be deleted at once. */
const MOST_DELETED = 100_000;
const ALL_FROM_REPOS = 20_000;
const SORTS = new Set(["full_path", "size", "physical", "stored", "frees", "ext", "versions", "last_seen", "first_seen", "in_latest", "source"]);

const oneOf = <T extends string>(values: readonly T[], value: unknown, usual: T): T => values.find((v) => v === value) ?? usual;

/** What is searched for and how it is listed: the address, and the choices that are remembered. */
function useAsk(repo: string) {
  const [view, set] = useView(repo, "search", SEARCH);
  const everyRepo = view.source === EVERY_REPO;
  const savedKind = usePref("search_kind");
  const kind: Kind = everyRepo ? "files" : oneOf(KINDS, savedKind, "files");
  const saved = String(usePref("page_size") ?? "500");
  const pageSize = SIZES.includes(saved) ? saved : "500";
  const sort = String(usePref("search_sort") ?? "stored");
  const recent = String(usePref("recent_backup") ?? "");
  const folders = {
    depth: Number(usePref("group_depth")) || 6, minDepth: Number(usePref("group_min_depth")) || 0, loose: usePref("group_loose") !== false,
    mode: oneOf<FolderMode>(FOLDER_MODES, usePref("group_depth_mode"), "deepest"),
  };
  const all = pageSize === "Infinite";
  const limit = all ? (everyRepo ? ALL_FROM_REPOS : ALL_AT_ONCE) : Number(pageSize);
  const page = all ? 1 : Math.max(1, view.page);
  const ask: Ask = {
    view, recent, dedupe: usePref("search_dedupe") === true, dedupeBy: usePref("search_dedupe_by") === "content" ? "content" : "path", words: useWords(), kind, folders,
    sort: SORTS.has(sort) ? sort : "stored", descending: usePref("search_dir") !== "asc", limit, offset: (page - 1) * limit,
  };
  // Anything but another page starts over at the first one.
  const change = (part: Partial<typeof view>) => set({ page: 1, ...part });
  return { ask, change, everyRepo, pageSize, page };
}

type Asked = ReturnType<typeof useAsk>;
const save = (prefs: Record<string, unknown>) => void savePrefs(prefs).catch(notifyFailure);

/** Every way back to a list without a filter. */
const useClear = ({ ask: { view, recent }, change }: Asked) => {
  const go = (part: Partial<SearchView>) => { if (recent) save({ recent_backup: "" }); change({ ...SEARCH, ...part }); };
  const { page: _page, view: _view, ...rest } = view;
  return {
    isSet: recent !== "" || Object.entries(rest).some(([name, value]) => value !== SEARCH[name as keyof SearchView]),
    all: () => go({}),
    /** Leaves the words, and what the folder list is about. */
    filters: ({ words }: Pick<InStep, "words">) => go({ q: words, folderGb: view.folderGb, folderFiles: view.folderFiles }),
  };
};

/** Beside the number of results: the text, the filters, and the source go. */
function ClearLink({ asked }: { asked: Asked }) {
  const { t } = useTranslation("search");
  const { isSet, all } = useClear(asked);
  if (!isSet) return null;
  return <button type="button" title={t("clearTip")} data-testid="search-clear" onClick={all} className="tap shrink-0 text-muted underline underline-offset-2 hover:text-fg">{t("clear")}</button>;
}

function SearchToolbar({ repo, asked, exports, total, typed }: { repo: string; asked: Asked; exports: { exportCsv: MenuEntry; layout: MenuEntry }; total: number | null; typed: TypedFor | undefined }) {
  const { t } = useTranslation("search");
  const { ask: { view, recent, dedupe, dedupeBy, kind }, ask, change, everyRepo } = asked;
  const sourceName = useSourceName(repo);
  const { data: sources = [] } = useTabQuery(sourcesQuery(repo));
  const headerOnly = usePref("header_search_only") === true;
  const setRecent = (days: string) => { save({ recent_backup: days }); change({}); };
  // What was typed shows in the boxes, too, and changing one takes it out of the text.
  const step = inStep(view, change, typed);
  const { shown } = step;
  const filters = { view: shown, change: step.change, recent, setRecent, others: step.others };
  const saved = useSavedSearches(repo, ask, change);
  const wordChoice = useWordChoice(() => change({}));
  const chips = useFilterChips(filters);
  const { filters: clearFilters } = useClear(asked);
  const clear = () => clearFilters(step);
  const items: ToolItem[] = [
    ...(headerOnly ? [] : [{
      id: "box", least: 9,
      node: <LateInput type="search" value={view.q} onCommit={(q) => change({ q })} placeholder={t("box")} title={t("boxTip")} aria-label={t("box")} data-testid="search-box" wait={300} className="h-(--ctl-h) max-w-[30rem] bg-surface phone:h-10" />,
    }]),
    {
      id: "source", choice: t("source"), tip: t("source"), testId: "search-source", value: view.source, leaves: 6,
      choices: [{ id: EVERY_REPO, label: t("everyRepo") }, { id: "", label: t("everySource") }, ...sources.toSorted(bySource).map((s) => ({ id: s, label: sourceName(s) }))],
      onChoose: (source) => change({ source }),
    },
    { id: "deleted", check: t("deleted"), tip: t("deletedTip"), testId: "search-deleted", leaves: 3, on: shown.deleted, set: (deleted: boolean) => step.change({ deleted }) },
    { id: "big", check: t("big"), tip: t("bigTip"), testId: "search-big", leaves: 2, on: view.big, set: (big: boolean) => change({ big }) },
    ...(chips.length ? [{ id: "chips", node: chips.length > 3 ? <FilterCount chips={chips} onClear={clear} /> : <FilterChips chips={chips} />, short: <FilterCount chips={chips} onClear={clear} /> }] : []),
    { id: "more", node: <MoreFilters {...filters} onClear={clear} /> },
    { id: "dedupe", button: t("dedupe"), tip: t(dedupeBy === "content" ? "dedupeContent" : "dedupePath"), testId: "search-dedupe", leaves: 1, on: dedupe, run: () => { save({ search_dedupe: !dedupe }); change({}); } },
    {
      id: "kind", choice: t("kind.label"), value: kind, beside: true, testId: "search-kind", leaves: 5, tip: everyRepo ? t("kind.oneRepo") : undefined,
      choices: KINDS.map((id) => ({ id, label: t(`kind.${id}`), off: everyRepo && id !== "files", ...(id !== "files" && { tip: everyRepo ? t("kind.oneRepo") : t(`kind.${id}Tip`) }) })),
      onChoose: (next) => { save({ search_kind: next }); change({}); },
    },
    { id: "help", end: true, node: <Help docs="search">{t("help")}</Help> },
  ];
  // Every match, not only this page: the server writes that file itself.
  const exportAll = () => {
    const query = new URLSearchParams({ repo, sort: ask.sort, dir: ask.descending ? "desc" : "asc", filename: exportName("search", { about: view.q.trim(), repo: shortNameNow(repo) }) });
    for (const [name, value] of Object.entries(filterQuery(ask))) if (value !== undefined) query.set(name, String(value));
    window.open(appUrl(`/api/search/export?${query}`), "_blank", "noopener");
  };
  const wholeList = kind === "files" && !everyRepo;
  // The same filters as the list, so it takes what is found and nothing else.
  const deleteAll = () => {
    const { q, source, ext, hide, deleted, big, minGb, maxGb, versions, shared, from, to } = view;
    const isNarrowed = [q, source, ext, hide, deleted, big, minGb, maxGb, versions, shared, from, to, recent].some(Boolean);
    if (!isNarrowed) return notifyWarning(t("menu.noFilter"));
    showDeleteFolder(repo, {
      source: source || null,
      filters: {
        query: q, words: ask.words, ext: ext || null, ext_exclude: hide || null, deleted_only: deleted, over_gb: big ? 1 : 0, min_gb: Number(minGb) || 0, max_gb: Number(maxGb) || 0,
        min_versions: Number(versions) || 0, shared_min: Number(shared) || 0, date_from: from || null, date_to: to || null, first_from: filterQuery(ask).first_from ?? null,
      },
    });
  };
  const menu: MenuEntry[] = [
    { heading: t("menu.this") },
    wholeList ? { id: "export-csv", label: t("menu.all", { total: format.count(total ?? 0) }), testId: "export-csv", run: exportAll } : exports.exportCsv,
    exports.layout,
    ...(wholeList && total ? ["line" as const, {
      id: "delete-all", label: t("menu.delete", { total: format.count(total) }), testId: "delete-all", danger: true, off: total > MOST_DELETED ? t("menu.tooMany", { most: format.count(MOST_DELETED) }) : null, run: deleteAll,
    }] : []),
    "line",
    ...saved,
    "line",
    ...wordChoice,
    "line",
    { heading: t("menu.views") },
    { id: "old-versions", label: t("old.title"), testId: "old-versions-open", off: everyRepo ? t("kind.oneRepo") : null, run: () => change({ view: "old" }) },
  ];
  return <Toolbar items={items} menu={menu} label={t("toolbar")} />;
}

/** Said in place of rows, with the way out when filters are why. */
function Nothing({ asked, typed }: { asked: Asked; typed: TypedFor | undefined }) {
  const { t } = useTranslation("search");
  const { ask: { view, recent }, change } = asked;
  const { q: _q, page: _page, view: _view, ...filters } = view;
  const step = inStep(view, change, typed);
  const { filters: clear } = useClear(asked);
  const filtered = recent !== "" || step.words !== view.q || Object.entries(filters).some(([name, value]) => value !== SEARCH[name as keyof typeof SEARCH]);
  return (
    <div className="flex flex-col items-center gap-2">
      {view.q ? t("noneFor", { text: view.q }) : t(filtered ? "noneFiltered" : "none")}
      {step.unread.map((text) => <span key={text} className="text-xs text-muted">{t("unread", { text })}</span>)}
      {filtered && <Button onClick={() => clear(step)}>{t("filters.clear")}</Button>}
    </div>
  );
}

/** What a list holds, in words. */
function useLine(asked: Asked, page: Page | undefined): string {
  const { t } = useTranslation("search");
  const label = useRepoLabel();
  if (!page || (!page.total && !page.folders)) return "";
  const { ask: { kind, limit, offset, folders }, everyRepo } = asked;
  const { total } = page;
  const results = t("line.results", { count: total, shown: format.count(total) });
  const files = page.hits.filter((h) => !("kind" in h)).length;
  return [
    kind === "both" ? t("line.filesAndFolders", { files: t("line.files", { count: total, shown: format.count(total) }), folders: t("line.folders", { count: page.folders, shown: format.count(page.folders) }) })
      : everyRepo ? t("line.inRepos", { results, count: page.searched?.length ?? 0 }) : results,
    total > limit && t("line.showing", { from: format.count(offset + 1), to: format.count(Math.min(offset + files, total)) }),
    !!page.reach && total > page.reach && t("line.reach", { reach: format.count(page.reach) }),
    !!page.skipped?.length && t("line.skipped", { repos: page.skipped.map(label).join(", ") }),
    kind === "both" && folders.minDepth > folders.depth && t("folders.impossible"),
  ].filter(Boolean).join(" · ");
}

const NO_HITS: Page["hits"] = [];

function Files({ repo, asked }: { repo: string; asked: Asked }) {
  const { t } = useTranslation(["search", "shell"]);
  const { ask, change, everyRepo, pageSize, page } = asked;
  const query = useTabQuery(searchQuery(repo, ask));
  const { data } = query;
  const names = { source: useSourceName(repo), repo: useRepoLabel() };
  const { rows, onVisible } = useRows(repo, ask, data?.hits ?? NO_HITS, names);
  const { data: here } = useTabQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo) });
  const { data: building } = useTabQuery({ ...indexStatusQuery(repo), select: (s) => !!s.building });
  const may = usePermissions(repo);
  const [picked, setPicked] = useState<SearchRow[]>([]);
  const [cleared, setCleared] = useState(0);
  const { mode } = ask.folders;
  const spec = useMemo(() => filesTable(everyRepo, mode), [everyRepo, mode]);
  const line = useLine(asked, data);
  // Once per repository and order, since the list keeps its order until tomorrow.
  const open = useTabOpen();
  const unranked = open && data?.unranked ? `${repo} ${ask.sort}` : "";
  useEffect(() => {
    if (!unranked || told.has(unranked)) return;
    told.add(unranked);
    notifyWarning(t(building ? "unrankedSoon" : "unranked"));
  }, [unranked, building, t]);
  const reachable = data ? Math.min(data.total, data.reach ?? data.total) : 0;
  const pages = pageSize === "Infinite" ? 1 : Math.max(1, Math.ceil(reachable / ask.limit));
  const isPastEnd = open && !!data && !query.isPlaceholderData && page > pages;
  // An address can name a page that isn't there any more, and an empty list would say there is nothing.
  const toFirst = useEffectEvent(() => change({}));
  useEffect(() => { if (isPastEnd) toFirst(); }, [isPastEnd]);
  if (query.error && !data) return <ViewError title={t("failed")} error={query.error} onRetry={() => void query.refetch()} />;
  const sortBy = ({ column, descending }: Sort) => { save({ search_sort: column, search_dir: descending ? "desc" : "asc" }); change({}); };
  const exports = tableEntries(spec, rows, {
    name: t("shell:tabs.search"), repo: everyRepo ? undefined : here, about: ask.view.q.trim(), as: ask.kind === "both" ? "search-files-folders" : "search", label: t("menu.page"),
  });
  return (
    <>
      <SearchToolbar repo={repo} asked={asked} exports={exports} total={data?.total ?? null} typed={data?.typed} />
      {ask.kind === "both" && <FolderChoices view={ask.view} change={change} folders={ask.folders} />}
      <TableLine beside={<ClearLink asked={asked} />} end={line && <Pager page={page} pages={pages} onPage={(next) => change({ page: next })} size={pageSize} sizes={SIZES.map((id) => ({ id, label: id === "Infinite" ? t("infinite") : id }))}
        onSize={(size) => { save({ page_size: size }); change({}); }} />}>{line}</TableLine>
      <Table spec={spec} rows={rows} may={may} about={JSON.stringify(ask)} sort={{ column: ask.sort, descending: ask.descending }} onSort={sortBy} onVisible={onVisible} onSelect={setPicked} cleared={cleared}
        waiting={query.isPlaceholderData || query.isPending} empty={<Nothing asked={asked} typed={data?.typed} />} />
      {!everyRepo && <SelectionBar rows={picked} actions={spec.actions} may={may} onClear={() => setCleared((n) => n + 1)} />}
    </>
  );
}
const told = new Set<string>();

function Folders({ repo, asked }: { repo: string; asked: Asked }) {
  const { t } = useTranslation(["search", "shell"]);
  const { ask, change } = asked;
  const { mode } = ask.folders;
  const query = useTabQuery(foldersQuery(repo, ask));
  const { data } = query;
  const label = useRepoLabel();
  const { rows, onVisible } = useFolderRows(repo, ask, data?.rows ?? [], label(repo));
  const { data: here } = useTabQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo) });
  const may = usePermissions(repo);
  const [picked, setPicked] = useState<FolderRow[]>([]);
  const [cleared, setCleared] = useState(0);
  const spec = useMemo(() => foldersTable(mode), [mode]);
  if (query.error && !data) return <ViewError title={t("failed")} error={query.error} onRetry={() => void query.refetch()} />;
  const impossible = ask.folders.minDepth > ask.folders.depth;
  return (
    <>
      <SearchToolbar repo={repo} asked={asked} total={null} typed={data?.typed} exports={tableEntries(spec, rows, { name: t("folders.title"), repo: here, about: ask.view.q.trim() })} />
      <FolderChoices view={ask.view} change={change} folders={ask.folders} />
      <TableLine beside={<ClearLink asked={asked} />}>{data && [t("folders.line", { count: rows.length, depth: data.depth }), impossible && t("folders.impossible")].filter(Boolean).join(" · ")}</TableLine>
      <Table spec={spec} rows={rows} may={may} about={JSON.stringify([ask.view, ask.recent, ask.folders, ask.words])} onVisible={onVisible} onSelect={setPicked} cleared={cleared} waiting={query.isPlaceholderData || query.isPending} />
      <SelectionBar rows={picked} actions={spec.actions} may={may} onClear={() => setCleared((n) => n + 1)} />
    </>
  );
}

/** Finds files and folders across every snapshot. */
export function Search({ repo }: { repo: string }) {
  const asked = useAsk(repo);
  const headerOnly = usePref("header_search_only") === true;
  if (asked.ask.view.view === "old") return <OldVersions repo={repo} headerOnly={headerOnly} onBack={() => asked.change({ view: "" })} />;
  return (
    <section className="relative flex h-full flex-col gap-2">
      {asked.ask.kind === "folders" ? <Folders repo={repo} asked={asked} /> : <Files repo={repo} asked={asked} />}
    </section>
  );
}
