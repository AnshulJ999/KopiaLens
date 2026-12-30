import { FolderOpen } from "@phosphor-icons/react";
import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import type { Action } from "@/actions/action";
import type { Answer } from "@/api/schema";
import { drivesStateQuery } from "@/data/drives";
import { usePermissions } from "@/data/permissions";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { useDrives } from "@/screens/overview/facts/drives";
import { openLocation } from "@/screens/excluded/data";
import { Breadcrumbs } from "@/ui/Breadcrumbs";
import { Choice } from "@/ui/Choice";
import { Note } from "@/ui/parts";
import { NOTHING, type TableSpec } from "@/ui/table/columns";
import { Table } from "@/ui/table/Table";
import { ViewError } from "@/ui/ViewError";
import { besideQuery, driveName, openFolder, pathOn, type ToolsView, withList } from "./data";
import { ToolHead } from "./parts";

type Entry = Answer<"/api/drives/beside-backblaze", "get">["items"][number];

function compareTable(repo: string, drive: string, folder: string): TableSpec<Entry> {
  const go = (next: string) => openFolder(repo, next);
  const wayOf = (e: Entry) => (folder ? `${folder}/${e.name}` : e.name);
  const open: Action<Entry> = { id: "open", icon: FolderOpen, label: () => ({ key: "tree:open" }), applies: ([e]) => !!e?.is_dir, run: ([e]) => { if (e) go(wayOf(e)); } };
  const show: Action<Entry> = { id: "show-in-excluded", icon: FolderOpen, label: () => ({ key: "excluded:unsaved.show" }), run: ([e]) => { if (e) openLocation(repo, pathOn(drive, e.is_dir ? wayOf(e) : folder)); } };
  const size = (id: "backed_up" | "left_out" | "not_there") => ({ id, title: `tools:backblaze.columns.${id}` as const, tip: `tools:backblaze.tips.${id}` as const, min: 6.5, cell: { kind: "size" as const, value: (e: Entry) => (e.sums[id][0] ? e.sums[id][1] : NOTHING) } });
  return {
    id: "compare-backblaze", rowId: (e) => `${e.is_dir}/${e.name}`, sort: { column: "not_there", descending: true }, select: "one", empty: "excluded:empty", open: (e) => { if (e.is_dir) go(wayOf(e)); }, actions: [open, show],
    copy: { path: (e) => pathOn(drive, wayOf(e)) },
    columns: [
      { id: "name", title: "excluded:columns.name", card: "title", grows: true, min: 15, max: 70, cell: { kind: "name", value: (e) => e.name, folder: (e) => e.is_dir } },
      size("backed_up"), { ...size("not_there"), card: "value" }, size("left_out"),
      { id: "files", title: "tools:backblaze.columns.files", tip: "tools:backblaze.tips.files", cell: { kind: "count", value: (e) => e.sums.not_there[0] || NOTHING } },
    ],
  };
}

const useCompareTable = (repo: string, drive: string, folder: string) => useMemo(() => compareTable(repo, drive, folder), [repo, drive, folder]);

/** A folder of this computer beside what Backblaze has of it. */
export function CompareBackblaze({ repo, view, change }: { repo: string; view: ToolsView; change: (part: Partial<ToolsView>, step?: boolean) => void }) {
  const { t } = useTranslation(["tools", "files", "excluded"]);
  const may = usePermissions(repo);
  const { data: state } = useTabQuery(drivesStateQuery);
  const known = useDrives();
  const drives = state ? withList(state.drives) : [];
  // Without a choice, the drive Backblaze matters most for
  const [most] = known.drives.filter((d) => d.computer === null).toSorted((a, b) => b.backblaze[1] - a.backblaze[1]);
  const drive = drives.find((d) => d.id === (view.drive || most?.id)) ?? drives[0];
  const path = drive ? pathOn(drive.path, view.folder) : "";
  const { data, error, isPending, isPlaceholderData, refetch } = useTabQuery({ ...besideQuery(repo, path), enabled: path !== "" });
  const top = drive?.path ?? "";
  const { folder: opened } = view;
  const spec = useCompareTable(repo, top, opened);
  const names = view.folder ? view.folder.split("/") : [];
  const [files, bytes] = data?.sums.not_there ?? [0, 0];
  return (
    <section className="flex h-full flex-col gap-3" data-testid="tool-page-backblaze">
      <ToolHead repo={repo} title={t("tools:backblaze.name")} about={data ? t(files ? "tools:backblaze.found" : "tools:backblaze.foundNone", { files: t("files:count", { count: files, shown: format.count(files) }), size: format.size(bytes) }) : t("tools:backblaze.about")}
        tools={drive && drives.length > 1 && <Choice label={t("tools:drive")} value={drive.id} choices={drives.map((d) => ({ id: d.id, label: driveName(d.path) }))} onChoose={(id) => change({ drive: id, folder: "" }, true)} />} />
      {drive && <Breadcrumbs crumbs={[{ id: "", label: driveName(drive.path) }, ...names.map((name, i) => ({ id: names.slice(0, i + 1).join("/"), label: name }))]} onOpen={(folder) => change({ folder }, true)} />}
      {error && !data ? <ViewError title={t("excluded:failed")} error={error} onRetry={() => void refetch()} /> : <Table spec={spec} rows={data?.items ?? []} may={may} about={path} waiting={isPending || isPlaceholderData} />}
      <Note className="shrink-0">{t("tools:backblaze.note")}</Note>
    </section>
  );
}
