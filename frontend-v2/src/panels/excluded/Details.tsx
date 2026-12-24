import { useTranslation } from "react-i18next";
import * as format from "@/format/format";
import { showExclude } from "@/panels/exclude/Exclude";
import type { Row } from "@/screens/excluded/table";
import { Button } from "@/ui/Button";
import { copyText } from "@/ui/copy";
import { ItemIcon } from "@/ui/icons/fileIcon";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Card, Cards } from "@/ui/panel/parts";
import { showBackUp } from "./BackUp";

function CloseButton() {
  const { t } = useTranslation("common");
  return <Button onClick={useClosePanel()}>{t("close")}</Button>;
}

function Details({ repo, row, onClose }: { repo: string; row: Row; onClose: () => void }) {
  const { t } = useTranslation(["excluded", "files"]);
  const actions = (
    <>
      <Button onClick={() => showBackUp(row.path)}>{t("excluded:actions.backUp")}</Button>
      {row.status !== "drive" && <Button onClick={() => showExclude(repo, [{ path: row.backupPath, folder: row.folder, source: null }])}>{t("files:exclude")}</Button>}
      <Button look="quiet" onClick={() => copyText(row.path)}>{t("files:copyPath")}</Button>
    </>
  );
  return (
    <Panel id="excluded-details" size="medium" title={<><ItemIcon path={row.name} folder={row.folder} /><span translate="no" className="truncate">{row.name}</span></>}
      subtitle={<span translate="no" className="font-mono">{row.path}</span>} onClose={onClose} footer={{ start: actions, end: <CloseButton /> }}>
      <div className="p-4">
        <Cards three>
          <Card field="total" name={t("excluded:columns.total")} value={row.unknown ? t(`excluded:unknown.${row.unknown}`) : format.size(row.total)} />
          <Card field="backed" look="ok" name={t("excluded:details.backed")} value={format.size(row.backed)} />
          <Card field="excluded" look={row.excluded ? "danger" : "plain"} name={t("excluded:columns.excluded")} value={format.size(row.excluded)} />
          <Card field="share" name={t("excluded:details.share")} value={row.share === null ? "—" : `${format.fixed(row.share, 1)}%`} />
          <Card field="files" name={t("excluded:details.files")} value={`${format.count(row.files)} / ${format.count(row.excludedFiles)}`} />
          <Card field="repo" name={t("excluded:details.repo")} value={row.repos || "—"} />
        </Cards>
      </div>
    </Panel>
  );
}

/** One line of Excluded with its figures large. */
export const showExcludedDetails = (repo: string, row: Row): void => showPanel((close) => <Details repo={repo} row={row} onClose={close} />);
