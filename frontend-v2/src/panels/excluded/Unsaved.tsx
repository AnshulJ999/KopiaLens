import { FolderOpen } from "@phosphor-icons/react";
import { queryOptions, useQuery } from "@tanstack/react-query";
import { useMemo } from "react";
import { useTranslation } from "react-i18next";
import type { Action } from "@/actions/action";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { repoKey } from "@/data/areas";
import { usePermissions } from "@/data/permissions";
import * as format from "@/format/format";
import { parentOf } from "@/format/paths";
import { openLocation } from "@/screens/excluded/data";
import { Button } from "@/ui/Button";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Callout, Note } from "@/ui/parts";
import { NOTHING, type TableSpec } from "@/ui/table/columns";
import { Table } from "@/ui/table/Table";
import { Missing } from "./Missing";

/** Not in a backup as they are now: they came since the last one, or changed since. */
type Kind = "fresh" | "changed";
const STATE = { fresh: "new", changed: "changed" } as const;

const filesQuery = (repo: string, kind: Kind) => queryOptions({
  queryKey: repoKey("excluded", repo, "unsaved", kind),
  queryFn: ({ signal }) => api.get("/api/drives/files", { query: { state: STATE[kind] }, signal }),
});
type File = Answer<"/api/drives/files", "get">["files"][number];

function filesTable(repo: string, close: () => void): TableSpec<File> {
  const show = (f: File) => { close(); openLocation(repo, parentOf(f.path) ?? f.path, f.computer ? f.drive : ""); };
  const open: Action<File> = { id: "show-in-excluded", icon: FolderOpen, label: () => ({ key: "excluded:unsaved.show" }), applies: (rows) => rows.length === 1, run: ([f]) => f && show(f) };
  return {
    id: "unsaved-files", rowId: (f) => f.drive + f.path, sort: { column: "size", descending: true }, select: "one", empty: "excluded:unsaved.none", open: show, actions: [open], copy: { path: (f) => f.path },
    columns: [
      { id: "path", title: "excluded:unsaved.file", card: "title", grows: true, min: 18, max: 200, cell: { kind: "path", value: (f) => f.path, files: true } },
      { id: "computer", title: "excluded:unsaved.computer", optional: true, cell: { kind: "text", value: (f) => f.computer ?? NOTHING } },
      { id: "size", title: "excluded:then.columns.size", card: "value", min: 5.5, cell: { kind: "size", value: (f) => f.bytes } },
      { id: "modified", title: "excluded:columns.modified", card: "note", cell: { kind: "time", value: (f) => f.changed || NOTHING } },
    ],
  };
}

function Close() {
  const { t } = useTranslation("common");
  return <Button onClick={useClosePanel()}>{t("close")}</Button>;
}

function Files({ repo, kind }: { repo: string; kind: Kind }) {
  const { t } = useTranslation(["excluded", "files"]);
  const close = useClosePanel();
  const may = usePermissions(repo);
  const { data, error, isPending } = useQuery(filesQuery(repo, kind));
  const spec = useMemo(() => filesTable(repo, close), [repo, close]);
  return (
    <div className="flex h-[min(34rem,70vh)] flex-col gap-2 p-4 phone:h-[calc(100dvh-9rem)]">
      <Note>{t(`excluded:unsaved.about.${kind}`)}{data && data.count > data.files.length && ` ${t("excluded:unsaved.biggest", { count: data.files.length, shown: format.count(data.files.length) })}`}</Note>
      {error ? <Callout danger role="alert">{error.message}</Callout> : <Table spec={spec} rows={data?.files ?? []} may={may} waiting={isPending} />}
    </div>
  );
}

function Unsaved({ repo, kind, onClose }: { repo: string; kind: Kind; onClose: () => void }) {
  const { t } = useTranslation(["excluded", "files"]);
  const { data } = useQuery(filesQuery(repo, kind));
  return (
    <Panel id="unsaved" size="large" title={t(`excluded:unsaved.title.${kind}`)} docs="excluded" onClose={onClose} footer={{ end: <Close /> }}
      subtitle={data && `${t("files:count", { count: data.count, shown: format.count(data.count) })} · ${format.size(data.bytes)}`}>
      <Files repo={repo} kind={kind} />
    </Panel>
  );
}

/** Lists the files behind a figure of the Dashboard. */
export const showUnsaved = (repo: string, kind: Kind | "missing"): void =>
  showPanel((close) => (kind === "missing" ? <Missing repo={repo} onClose={close} /> : <Unsaved repo={repo} kind={kind} onClose={close} />));
