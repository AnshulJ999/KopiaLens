import { useTranslation } from "react-i18next";
import { say } from "@/text/text";
import { Button } from "@/ui/Button";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Facts, Note } from "@/ui/parts";
import { cellText } from "@/ui/table/cells";
import type { TableSpec } from "@/ui/table/columns";

function CloseButton() {
  const { t } = useTranslation("common");
  return <Button onClick={useClosePanel()}>{t("close")}</Button>;
}

function Entry({ rows, raw, onClose }: { rows: readonly (readonly [name: string, value: string])[]; raw: string; onClose: () => void }) {
  const { t } = useTranslation("logs");
  return (
    <Panel id="log-entry" size="medium" title={t("entry.title")} onClose={onClose} footer={{ end: <CloseButton /> }}>
      <div className="space-y-3 p-4">
        <Facts rows={rows} />
        {raw && <div><Note className="mb-1">{t("entry.raw")}</Note><pre translate="no" className="rounded-md border border-bd bg-surface2 px-2.5 py-2 font-mono text-(length:--fs-xs) break-all whitespace-pre-wrap">{raw}</pre></div>}
      </div>
    </Panel>
  );
}

/** One line of a log with everything in it readable, where the table cuts what is long. */
export function showEntry<Row>({ columns }: TableSpec<Row>, row: Row, raw = ""): void {
  const rows = columns.map((c) => [say({ key: c.title }), cellText(c.cell, row)] as const).filter(([, value]) => value !== "");
  showPanel((close) => <Entry rows={rows} raw={raw} onClose={close} />);
}
