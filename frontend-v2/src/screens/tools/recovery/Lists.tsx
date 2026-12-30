import { useTranslation } from "react-i18next";
import { usePermissions } from "@/data/permissions";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { Button } from "@/ui/Button";
import { copyText } from "@/ui/copy";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Callout, Note } from "@/ui/parts";
import { NOTHING, type TableSpec } from "@/ui/table/columns";
import { Table } from "@/ui/table/Table";
import { driveName, lostFilesQuery, type Part, type Preview } from "../data";

type Order = Preview["order"][number];
type File = { path: string; bytes: number; changed: number };

/** Where Backblaze takes orders for restores. */
export const openBackblaze = (): void => { window.open("https://secure.backblaze.com/user_signin.htm", "_blank", "noopener"); };

const orderTable: TableSpec<Order> = {
  id: "recovery-order", rowId: (o) => o.path, sort: { column: "size", descending: true }, select: "one", empty: "table:nothing", actions: [], copy: { path: (o) => o.path },
  columns: [
    { id: "path", title: "tools:recovery.order.path", card: "title", grows: true, min: 18, max: 200, cell: { kind: "path", value: (o) => o.path } },
    { id: "files", title: "excluded:columns.files", card: "note", cell: { kind: "count", value: (o) => o.files } },
    { id: "size", title: "excluded:then.columns.size", card: "value", min: 5.5, cell: { kind: "size", value: (o) => o.bytes } },
  ],
};
const fileTable: TableSpec<File> = {
  id: "recovery-gone", rowId: (f) => f.path, sort: { column: "size", descending: true }, select: "one", empty: "tools:recovery.gone.none", actions: [], copy: { path: (f) => f.path },
  columns: [
    { id: "path", title: "excluded:unsaved.file", card: "title", grows: true, min: 18, max: 200, cell: { kind: "path", value: (f) => f.path, files: true } },
    { id: "size", title: "excluded:then.columns.size", card: "value", min: 5.5, cell: { kind: "size", value: (f) => f.bytes } },
    { id: "modified", title: "excluded:columns.modified", card: "note", cell: { kind: "time", value: (f) => f.changed || NOTHING } },
  ],
};
const TALL = "flex h-[min(34rem,68vh)] flex-col gap-2 p-4 phone:h-[calc(100dvh-10rem)]";

function OrderButtons({ order }: { order: readonly Order[] }) {
  const { t } = useTranslation(["tools", "common"]);
  return (
    <>
      <Button onClick={useClosePanel()}>{t("common:close")}</Button>
      <Button data-testid="copy-order" onClick={() => copyText(order.map((o) => o.path).join("\r\n"))}>{t("tools:recovery.order.copy")}</Button>
      <Button look="primary" onClick={openBackblaze}>{t("tools:recovery.order.open")}</Button>
    </>
  );
}

function OrderList({ order, count, drive, onClose }: { order: readonly Order[]; count: number; drive: string; onClose: () => void }) {
  const { t } = useTranslation("tools");
  const may = usePermissions("");
  return (
    <Panel id="recovery-order" size="large" title={t("recovery.order.title", { drive: driveName(drive) })} subtitle={t("recovery.order.about")} docs="drive-recovery" onClose={onClose} footer={{ end: <OrderButtons order={order} /> }}>
      <div className={TALL}>
        {count > order.length && <Note>{t("recovery.order.first", { count: order.length, shown: format.count(count) })}</Note>}
        <Table spec={orderTable} rows={order} may={may} />
      </div>
    </Panel>
  );
}
/** The folders and files to tick on Backblaze's website. */
export const showOrder = (order: readonly Order[], count: number, drive: string): void => showPanel((close) => <OrderList order={order} count={count} drive={drive} onClose={close} />);

function CloseButton() {
  const { t } = useTranslation("common");
  return <Button onClick={useClosePanel()}>{t("close")}</Button>;
}

function Gone({ repo, part, onClose }: { repo: string; part: Part; onClose: () => void }) {
  const { t } = useTranslation(["tools", "files", "excluded"]);
  const may = usePermissions(repo);
  const { data, error, isPending } = useTabQuery(lostFilesQuery(repo, part, "nowhere"));
  return (
    <Panel id="recovery-gone" size="large" title={t("tools:recovery.gone.title")} subtitle={data && `${t("files:count", { count: data.count, shown: format.count(data.count) })} · ${format.size(data.bytes)}`} docs="drive-recovery" onClose={onClose} footer={{ end: <CloseButton /> }}>
      <div className={TALL}>
        <Note>{t("tools:recovery.gone.about")}{data && data.count > data.files.length && ` ${t("excluded:missing.biggest", { shown: format.count(data.files.length) })}`}</Note>
        {error ? <Callout danger role="alert">{error.message}</Callout> : <Table spec={fileTable} rows={data?.files ?? []} may={may} waiting={isPending} />}
      </div>
    </Panel>
  );
}
/** What neither kopia nor Backblaze has, by name. */
export const showLostFiles = (repo: string, part: Part): void => showPanel((close) => <Gone repo={repo} part={part} onClose={close} />);
