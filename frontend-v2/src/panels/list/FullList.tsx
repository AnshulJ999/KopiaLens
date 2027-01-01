import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { useOpenPlace } from "@/address/place";
import { usePermissions } from "@/data/permissions";
import { appKey } from "@/data/areas";
import { shortNameNow } from "@/data/repoNames";
import { exportName } from "@/format/exportName";
import * as format from "@/format/format";
import { Button } from "@/ui/Button";
import { download } from "@/ui/download";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import type { TableSpec } from "@/ui/table/columns";
import { toCsv } from "@/ui/table/csv";
import { layoutNow } from "@/ui/table/layouts";
import { Table } from "@/ui/table/Table";

/** A list this long is worth its own table even when nothing of it is cut. */
const LONG = 50;

/** Whether a list in a panel offers to open whole: it is cut, or a table and a CSV would help. */
export const offersFullList = (shown: number, total: number): boolean => total > shown || shown > LONG;

interface Whole<Row> {
  title: string;
  spec: TableSpec<Row>;
  load: () => Promise<Row[]>;
  /** For the file's name. */
  name: string;
  about: string;
}

let opened = 0;

function CloseButton() {
  const { t } = useTranslation("common");
  return <Button onClick={useClosePanel()}>{t("close")}</Button>;
}

function FullList<Row>({ id, title, spec, load, name, about, onClose }: Whole<Row> & { id: number; onClose: () => void }) {
  const { t } = useTranslation(["table", "common"]);
  const { repo } = useOpenPlace();
  const may = usePermissions(repo);
  const { data, error } = useQuery({ queryKey: appKey("full-list", id), queryFn: load, gcTime: 0, staleTime: Infinity });
  return (
    <Panel id="full-list" size="wide" tall title={title} subtitle={data && t("rows", { count: data.length, shown: format.count(data.length) })} onClose={onClose}
      footer={{
        start: <Button disabled={!data?.length} onClick={() => data && download(exportName(name, { about, repo: shortNameNow(repo) }), toCsv(spec, data, layoutNow(spec.id)), "text/csv")}>{t("downloadCsv")}</Button>,
        end: <CloseButton />,
      }}>
      <div className="flex h-full flex-col p-3">
        {error && <p role="alert" className="text-xs text-danger">{error.message}</p>}
        <Table spec={spec} rows={data ?? []} may={may} waiting={!data && !error} />
      </div>
    </Panel>
  );
}

/** Opens every row of a list that a panel shows only the start of, as a table that can be saved. */
export function showFullList<Row>(whole: Whole<Row>): void {
  const id = ++opened;
  showPanel((close) => <FullList id={id} {...whole} onClose={close} />);
}

/** The button for it. */
export function FullListButton({ shown, total, onClick }: { shown: number; total: number; onClick: () => void }) {
  const { t } = useTranslation("table");
  return offersFullList(shown, total) && <Button look="quiet" className="h-5.5" onClick={onClick}>{total > shown ? t("showAll", { total: format.count(total) }) : t("asTable")}</Button>;
}
