import { Desktop } from "@phosphor-icons/react";
import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import { useView } from "@/address/view";
import { actionFor } from "@/actions/action";
import { crumbsOf, joinPath, useVolumes, type Volumes } from "@/data/backblaze";
import { useKopiaRepo } from "@/data/app";
import { type DrivesState, drivesStateQuery } from "@/data/drives";
import { usePermissions } from "@/data/permissions";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { withoutEnd } from "@/format/paths";
import { useIsPhone } from "@/look/layout";
import { Earlier } from "@/screens/excluded/Earlier";
import { Setup } from "@/screens/excluded/setup/Setup";
import { say } from "@/text/text";
import { Breadcrumbs } from "@/ui/Breadcrumbs";
import { Button } from "@/ui/Button";
import { Help } from "@/ui/Help";
import { Loading } from "@/ui/Loading";
import { type Column, NOTHING, PENDING, type TableSpec, type Tone, type Value } from "@/ui/table/columns";
import { Table } from "@/ui/table/Table";
import { Toolbar, type ToolItem } from "@/ui/toolbar/Toolbar";
import { ViewError } from "@/ui/ViewError";
import { openAction, type Thing, thingActions } from "./actions";
import { type BackupState, statePill, useTableEntries } from "./parts";
import { EXCLUDED, openInExcluded } from "./places";
import { coverageDrivesQuery, coverageQuery, type Entry, kopiaQuery } from "./queries";

interface Row extends Thing {
  state: BackupState;
  backed: number;
  excluded: number;
  backedFiles: number;
  excludedFiles: number;
  rule: string | null;
  /** What Kopia backs up of the same folder: worked out after the list is there. */
  kopia: Value<number>;
  repos: readonly string[];
}

const SHOWN = ["excluded", "backed", "all"] as const;
type Shown = (typeof SHOWN)[number];
const shows = (show: Shown, { state }: Row): boolean =>
  show === "all" || state === "drive" || (show === "backed" ? state === "backed" || state === "mixed" : state !== "backed");

const REPO_TONE: Record<string, Tone> = { 1: "accent", bz: "danger" };

function coverageTable(repo: string, v: Volumes, drives: boolean, hasKopia: boolean): TableSpec<Row> {
  const { ruleFolder, ruleName, ruleFile } = thingActions(repo, v);
  const same = (row: Row): Thing => row;
  const into = (row: Row) => { if (row.folder) openInExcluded(repo, row.path); };
  const kopia: Column<Row> = {
    id: "kopia", title: "backblaze:columns.kopia", tip: "backblaze:tips.kopia", min: 7,
    cell: { kind: "size", value: (r) => r.kopia, before: (r) => r.repos.map((id) => ({ label: id, tone: REPO_TONE[id] ?? "neutral" })) },
  };
  return {
    id: "bz-excluded", rowId: (r) => r.path, sort: drives ? { column: "name", descending: false } : { column: "excluded", descending: true }, select: "one", empty: "backblaze:empty", open: into,
    actions: [openAction<Row>(into, (r) => r.folder), ...[ruleFolder, ruleName, ruleFile].map((a) => actionFor(a, same))],
    copy: { path: (r) => r.path },
    columns: [
      { id: "name", title: "backblaze:columns.name", card: "title", grows: true, min: 15, max: 200, cell: { kind: "name", value: (r) => r.name, folder: (r) => r.folder } },
      { id: "status", title: "backblaze:columns.status", card: "note", cell: { kind: "pills", value: (r) => [statePill(r.state)] }, sort: { by: "value", key: (r) => r.state } },
      { id: "backed", title: "backblaze:columns.backedUp", tip: "backblaze:tips.backedUp", min: 5.5, cell: { kind: "size", value: (r) => r.backed } },
      { id: "excluded", title: "backblaze:columns.excluded", tip: "backblaze:tips.excluded", card: "value", cardText: (r) => say({ key: "backblaze:excluded.size", values: { size: format.size(r.excluded) } }), min: 5.5, cell: { kind: "size", value: (r) => r.excluded } },
      { id: "backed_files", title: "backblaze:columns.backedFilesShort", tip: "backblaze:tips.backedFiles", cell: { kind: "count", value: (r) => r.backedFiles } },
      { id: "excluded_files", title: "backblaze:columns.exclFiles", tip: "backblaze:tips.exclFiles", cell: { kind: "count", value: (r) => r.excludedFiles } },
      { id: "rule", title: "backblaze:columns.excludedBy", tip: "backblaze:tips.excludedBy", min: 9, max: 22, cell: { kind: "text", value: (r) => r.rule || NOTHING } },
      ...(v.here && hasKopia ? [kopia] : []),
    ],
  };
}

const NO_ROWS: Row[] = [];

/** The rows of a folder, or of all drives, as soon as Backblaze's side is known. */
function useRows(repo: string, v: Volumes, folder: string) {
  const top = useTabQuery({ ...coverageDrivesQuery(repo), enabled: folder === "" });
  const listed = useTabQuery({ ...coverageQuery(repo, folder), enabled: folder !== "" });
  const { data: kopia, isError } = useTabQuery({ ...kopiaQuery(repo, folder), enabled: folder !== "" && v.here });
  const rows = useMemo((): Row[] => {
    if (!folder) {
      return (top.data?.drives ?? []).map((d) => ({
        path: d.path, name: d.label, folder: true, state: "drive", backed: d.backed_bytes, excluded: d.excluded_bytes, backedFiles: d.backed_files, excludedFiles: d.excluded_files, rule: null,
        kopia: d.kopia_backed_files ? d.kopia_backed_bytes : null, repos: [],
      }));
    }
    if (!listed.data) return NO_ROWS;
    const { prefix, items } = listed.data;
    const there = kopia?.prefix === prefix ? kopia.coverage : null;
    const row = (e: Entry): Row => {
      const same = there?.[v.sep === "\\" ? e.name.toLowerCase() : e.name];
      return {
        path: joinPath(v, prefix, e.name), name: e.name, folder: e.is_dir, state: e.status, backed: e.backed_bytes, excluded: e.excluded_bytes, backedFiles: e.backed_files, excludedFiles: e.excluded_files,
        rule: e.excl_rule, kopia: same?.files ? same.bytes : there || isError ? null : PENDING, repos: same?.files ? same.repos : [],
      };
    };
    return items.map(row);
  }, [folder, top.data, listed.data, kopia, isError, v]);
  return { rows, asked: folder ? listed : top, top: top.data };
}

/** Says which drives still need a list before their left-out files can show, and leads to where that is set up. */
function NeedsLists({ volumes, state, onSetUp }: { volumes: Volumes; state: DrivesState | undefined; onSetUp: () => void }) {
  const { t } = useTranslation(["backblaze", "overview"]);
  if (!volumes.here || !state?.available || state.locked) return null;
  const isListed = (root: string) => state.drives.some((d) => d.on && withoutEnd(d.path).toLowerCase() === withoutEnd(root).toLowerCase());
  const without = volumes.drives.filter((d) => state.drives.some((x) => withoutEnd(x.path).toLowerCase() === withoutEnd(d.root).toLowerCase()) && !isListed(d.root)).map((d) => d.label);
  if (state.set_up && !without.length) return null;
  return (
    <div data-testid="bz-needs-lists" className="flex shrink-0 flex-wrap items-center gap-3 rounded border border-bd bg-surface p-3 text-sm">
      <p className="min-w-60 flex-1">{state.set_up ? t("backblaze:needsLists.some", { count: without.length, drives: without.join(", ") }) : t("backblaze:needsLists.all")}</p>
      <Button look={state.set_up ? "normal" : "primary"} data-testid="bz-set-up-lists" onClick={onSetUp}>{t("overview:driveList.setUp")}</Button>
    </div>
  );
}

/** The tab, the page that sets up the lists of the drives, or a drive as it was on an earlier day. */
export function Excluded({ repo }: { repo: string }) {
  const [{ page, folder, day }, change] = useView(repo, "excluded", EXCLUDED);
  const { data: state } = useTabQuery(drivesStateQuery);
  const leave = () => change({ page: "" }, true);
  if (page === "setup" && !state) return <Loading />;
  if (page === "setup" && state?.available && !state.locked) return <Setup state={state} onDone={leave} onLater={leave} />;
  if (folder && day && state?.set_up) return <Earlier repo={repo} />;
  return <Coverage repo={repo} state={state} onSetUp={() => change({ page: "setup" }, true)} />;
}

/** What Backblaze leaves out, folder by folder, and whether Kopia has it. */
function Coverage({ repo, state, onSetUp }: { repo: string; state: DrivesState | undefined; onSetUp: () => void }) {
  const { t } = useTranslation(["backblaze", "shell"]);
  const hasKopia = useKopiaRepo(repo) !== null;
  const volumes = useVolumes(repo);
  const may = usePermissions(repo);
  const phone = useIsPhone();
  const [view, change] = useView(repo, "excluded", EXCLUDED);
  const { folder } = view;
  const show = SHOWN.find((s) => s === view.show) ?? "all";
  const { rows: all, asked, top } = useRows(repo, volumes, folder);
  const rows = all.filter((r) => shows(show, r));
  const drives = folder === "";
  const spec = useMemo(() => coverageTable(repo, volumes, drives, hasKopia), [repo, volumes, drives, hasKopia]);
  const menu = useTableEntries(repo, spec, rows, t("shell:tabs.excluded"));
  if (asked.error && !asked.data) return <ViewError title={t("failed")} error={asked.error} onRetry={() => void asked.refetch()} />;
  const crumbs = [{ id: "", label: t("allDrives") }, ...crumbsOf(volumes, folder).map((c) => ({ id: c.path, label: c.label }))];
  const path = <Breadcrumbs crumbs={crumbs} onOpen={(to) => openInExcluded(repo, to)} />;
  const line = folder ? t("excluded.items", { count: all.length, n: format.count(all.length) }) : top ? t("excluded.drives", { count: top.drives.length, size: format.size(top.grand_bytes) }) : "";
  const items: ToolItem[] = [
    { id: "top", button: t("allDrives"), icon: Desktop, tip: t("allDrives"), testId: "bz-all-drives", leaves: 1, run: () => openInExcluded(repo, "") },
    { id: "show", choice: t("excluded.show"), beside: true, testId: "bz-show", leaves: 3, value: show, choices: SHOWN.map((id) => ({ id, label: t(`excluded.${id}`) })), onChoose: (next) => change({ show: next }) },
    ...(phone ? [] : [{ id: "path", least: 13, node: path }]),
    { id: "line", end: true, leaves: 2, text: line, info: line },
    { id: "help", end: true, node: <Help>{t("excluded.help")}</Help> },
  ];
  return (
    <section className="flex h-full flex-col gap-2">
      <Toolbar items={items} menu={menu} label={t("shell:tabs.excluded")} />
      {phone && path}
      <NeedsLists volumes={volumes} state={state} onSetUp={onSetUp} />
      <Table spec={spec} rows={rows} may={may} about={folder} waiting={asked.isPlaceholderData || asked.isPending} />
    </section>
  );
}
