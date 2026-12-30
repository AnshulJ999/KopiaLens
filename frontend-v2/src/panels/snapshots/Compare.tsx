import { keepPreviousData, queryOptions, useQuery } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { PickedSnapshot } from "@/actions/snapshots";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { repoKey } from "@/data/areas";
import { folderOf } from "@/data/owners";
import { usePermissions } from "@/data/permissions";
import * as format from "@/format/format";
import { separatorOf } from "@/format/paths";
import { join } from "@/screens/excluded/table";
import { say } from "@/text/text";
import { Button } from "@/ui/Button";
import { copyText } from "@/ui/copy";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Callout, Note, Segments } from "@/ui/parts";
import { NOTHING, type TableSpec, type Tone } from "@/ui/table/columns";
import { Table } from "@/ui/table/Table";

const compareQuery = (repo: string, older: string, newer: string) => queryOptions({
  queryKey: repoKey("snapshots", repo, "compare", older, newer),
  queryFn: ({ signal }) => api.get("/api/snapshots/diff", { query: { repo, id1: older, id2: newer, rows: true }, signal }),
  staleTime: Infinity,
  placeholderData: keepPreviousData,
});

type Rows = NonNullable<Answer<"/api/snapshots/diff", "get">["rows"]>;
type Difference = Rows["items"][number];
const KINDS = ["added", "changed", "removed"] as const;
type Shown = "all" | (typeof KINDS)[number];
const TONE: Record<Difference["what"], Tone> = { added: "ok", changed: "accent", removed: "danger" };

const table = (folder: string): TableSpec<Difference> => {
  const inFull = (d: Difference) => join(folder, d.path.replaceAll("/", separatorOf(folder)));
  return {
    id: "snapshot-differences", rowId: (d) => d.path, sort: { column: "after", descending: true }, select: "one", empty: "snapshots:compare.same", actions: [], copy: { path: inFull },
    columns: [
      { id: "path", title: "snapshots:compare.file", card: "title", grows: true, min: 18, max: 200, cell: { kind: "path", value: (d) => d.path, files: true } },
      { id: "what", title: "snapshots:compare.what", card: "note", min: 6, sort: { by: "value", key: (d) => d.what }, cell: { kind: "pills", value: (d) => [{ label: say({ key: `snapshots:compare.is.${d.what}` }), tone: TONE[d.what] }] } },
      { id: "before", title: "snapshots:compare.before", min: 5.5, cell: { kind: "size", value: (d) => d.before ?? NOTHING } },
      // A deleted file stands where its size had it
      { id: "after", title: "snapshots:compare.after", card: "value", min: 5.5, sort: { by: "value", key: (d) => d.after ?? d.before ?? 0 }, cell: { kind: "size", value: (d) => d.after ?? NOTHING } },
    ],
  };
};

function Buttons({ command }: { command: string | undefined }) {
  const { t } = useTranslation("common");
  const close = useClosePanel();
  return <><Button look="quiet" disabled={!command} onClick={() => copyText(command ?? "")}>{t("copyCommand")}</Button><Button onClick={close}>{t("close")}</Button></>;
}

function Differences({ repo, folder, rows }: { repo: string; folder: string; rows: Rows }) {
  const { t } = useTranslation("snapshots");
  const [shown, setShown] = useState<Shown>("all");
  const may = usePermissions(repo);
  const spec = useMemo(() => table(folder), [folder]);
  const list = useMemo(() => (shown === "all" ? rows.items : rows.items.filter((d) => d.what === shown)), [rows, shown]);
  if (!rows.count) return <Note className="p-4">{t("compare.same")}</Note>;
  const choices = [
    { id: "all" as const, label: t("compare.all", { shown: format.count(rows.count) }) },
    ...KINDS.map((id) => ({ id, label: t(`compare.sum.${id}`, { shown: format.count(rows[id][0]), size: format.size(rows[id][1]) }), off: !rows[id][0] })),
  ];
  return (
    <div className="flex h-[min(38rem,72vh)] flex-col gap-2 p-4">
      <div><Segments label={t("compare.what")} data-testid="compare-kinds" value={shown} choices={choices} onChoose={setShown} /></div>
      {rows.count > rows.items.length && <Note>{t("compare.biggest", { shown: format.count(rows.items.length) })}</Note>}
      <Table spec={spec} rows={list} may={may} about={shown} />
    </div>
  );
}

function Compare({ older, newer, onClose }: { older: PickedSnapshot; newer: PickedSnapshot; onClose: () => void }) {
  const { t } = useTranslation("snapshots");
  const { data, error } = useQuery(compareQuery(older.repo, older.id, newer.id));
  const folder = folderOf(newer.source);
  return (
    <Panel id="compare-snapshots" size="large" title={t("compare.title")} docs="snapshots" onClose={onClose} footer={{ end: <Buttons command={data?.command} /> }}
      subtitle={<><span translate="no">{folder}</span>{` · ${t("compare.range", { from: format.moment(older.start_time), to: format.moment(newer.start_time) })}`}</>}>
      {error ? <Callout danger role="alert" className="m-4">{error.message}</Callout> : data?.rows ? <Differences repo={older.repo} folder={folder} rows={data.rows} /> : <Note aria-live="polite" className="p-4">{t("compare.running")}</Note>}
    </Panel>
  );
}

/** What came, changed, and went between two snapshots, whichever was picked first. */
export function showCompare(rows: readonly PickedSnapshot[]): void {
  const [older, newer] = rows.toSorted((a, b) => a.start_time.localeCompare(b.start_time));
  if (older && newer) showPanel((close) => <Compare older={older} newer={newer} onClose={close} />);
}
