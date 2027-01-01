import { ClockCounterClockwise, FolderOpen } from "@phosphor-icons/react";
import { keepPreviousData, queryOptions, useQuery } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Action } from "@/actions/action";
import { restoreItems } from "@/actions/changes";
import type { PickedSnapshot } from "@/actions/snapshots";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { repoKey } from "@/data/areas";
import { usePermissions } from "@/data/permissions";
import * as format from "@/format/format";
import { Breadcrumbs } from "@/ui/Breadcrumbs";
import { Button } from "@/ui/Button";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Note } from "@/ui/parts";
import { NOTHING, type TableSpec } from "@/ui/table/columns";
import { Table } from "@/ui/table/Table";

type Entry = Answer<"/api/snapshots/browse", "get">["entries"][number];

const folderQuery = ({ repo, source, id }: PickedSnapshot, path: string) => queryOptions({
  queryKey: repoKey("snapshots", repo, "browse", source, id, path),
  queryFn: ({ signal }) => api.get("/api/snapshots/browse", { query: { repo, source, snapshot_id: id, path }, signal }),
  placeholderData: keepPreviousData,
});

const isFolder = (e: Entry) => e.type === "d";

function browseTable({ repo, source, id }: PickedSnapshot, into: (path: string) => void): TableSpec<Entry> {
  const open: Action<Entry> = { id: "open", icon: FolderOpen, label: () => ({ key: "tree:open" }), applies: ([e]) => !!e && isFolder(e), run: ([e]) => { if (e) into(e.full_path); } };
  const restore: Action<Entry> = {
    id: "restore", icon: ClockCounterClockwise, label: () => ({ key: "files:restore" }), run: ([e]) => { if (e) restoreItems([{ repo, source, snapshot: id, path: e.full_path, folder: isFolder(e) }]); },
  };
  return {
    id: "browse", rowId: (e) => e.full_path, sort: { column: "name", descending: false }, select: "one", empty: "snapshots:browse.empty", actions: [open, restore], open: (e) => { if (isFolder(e)) into(e.full_path); },
    columns: [
      { id: "name", title: "tree:columns.name", card: "title", grows: true, min: 14, max: 60, cell: { kind: "name", value: (e) => e.name, folder: isFolder }, sort: { by: "value", key: (e) => `${isFolder(e) ? 0 : 1}|${e.name}` } },
      { id: "size", title: "tree:columns.size", card: "value", min: 5.5, cell: { kind: "size", value: (e) => e.size } },
      { id: "files", title: "tree:columns.files", cell: { kind: "count", value: (e) => e.files ?? NOTHING } },
      { id: "modified", title: "tree:columns.modified", card: "note", cell: { kind: "time", value: (e) => e.mtime || NOTHING } },
      { id: "actions", title: "snapshots:browse.actions", align: "center", cell: { kind: "actions", actions: [restore] } },
    ],
  };
}

function Buttons({ snapshot: { repo, source, id }, path }: { snapshot: PickedSnapshot; path: string | undefined }) {
  const { t } = useTranslation(["snapshots", "common"]);
  const close = useClosePanel();
  return (
    <>
      <Button onClick={close}>{t("common:close")}</Button>
      <Button look="primary" disabled={path === undefined} onClick={() => { if (path !== undefined) restoreItems([{ repo, source, snapshot: id, path, folder: true }]); }}>{t("snapshots:browse.restore")}</Button>
    </>
  );
}

function Browse({ snapshot, onClose }: { snapshot: PickedSnapshot; onClose: () => void }) {
  const { t } = useTranslation("snapshots");
  const may = usePermissions(snapshot.repo);
  const [path, setPath] = useState("");
  const { data, error, isPlaceholderData, isPending } = useQuery(folderQuery(snapshot, path));
  const spec = useMemo(() => browseTable(snapshot, setPath), [snapshot]);
  const entries = error ? [] : data?.entries ?? [];
  const folders = entries.filter(isFolder).length;
  const counts = `${t("browse.folders", { count: folders })} · ${t("browse.files", { count: entries.length - folders })}`;
  return (
    <Panel id="browse-snapshot" size="large" tall title={t("browse.title", { when: format.moment(snapshot.start_time) })} subtitle={snapshot.sourceName} onClose={onClose}
      footer={{ start: <Note>{data && !error && counts}</Note>, end: <Buttons snapshot={snapshot} path={error ? undefined : data?.path} /> }}>
      <div className="flex h-full flex-col gap-2 p-3">
        <Breadcrumbs crumbs={(data?.crumbs ?? []).map((c) => ({ id: c.path, label: c.name }))} onOpen={setPath} />
        <Table spec={spec} rows={entries} may={may} about={data?.path ?? ""} waiting={isPlaceholderData || isPending} empty={error ? <span role="alert" className="text-danger">{error.message}</span> : undefined} />
      </div>
    </Panel>
  );
}

/** A snapshot's folders one at a time, read from kopia: for repositories that have no index to build Tree from. */
export const showBrowse = (snapshot: PickedSnapshot): void => showPanel((close) => <Browse snapshot={snapshot} onClose={close} />);
