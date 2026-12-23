import { useTranslation } from "react-i18next";
import { driveLabel, parentOf, type Volumes } from "@/data/backblaze";
import * as format from "@/format/format";
import { showInTree } from "@/screens/backblaze/places";
import type { FoundFile } from "@/screens/backblaze/queries";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { copyText } from "@/ui/copy";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { ruleForFile } from "./GenerateRule";

function Buttons({ repo, volumes, file }: { repo: string; volumes: Volumes; file: FoundFile }) {
  const { t } = useTranslation("backblaze");
  const close = useClosePanel();
  return (
    <div className="flex flex-wrap gap-2">
      <Button onClick={() => { close(); showInTree(repo, volumes, parentOf(volumes, file.full_path)); }}>{t("file.browse")}</Button>
      <Button onClick={() => ruleForFile(repo, file.name)}>{t("actions.ruleFile")}</Button>
      <Button onClick={() => copyText(file.full_path)}>{t("actions.copyPath")}</Button>
    </div>
  );
}

function FileDetails({ repo, volumes, file, onClose }: { repo: string; volumes: Volumes; file: FoundFile; onClose: () => void }) {
  const { t } = useTranslation("backblaze");
  const facts = [
    { id: "size", name: t("columns.size"), value: format.size(file.size) },
    { id: "status", name: t("columns.status"), value: t(file.excluded ? "file.excluded" : "file.backedUp"), edge: file.excluded ? "border-danger-bd" : "border-ok-bd" },
    { id: "drive", name: t("columns.drive"), value: driveLabel(volumes, file.drive) },
  ];
  return (
    <Panel id="bz-file" size="medium" title={<span className="break-all" translate="no">{file.full_path}</span>} onClose={onClose}>
      <div className="space-y-3 p-4">
        <dl className="grid grid-cols-3 gap-2 phone:grid-cols-2">
          {facts.map(({ id, name, value, edge }) => (
            <div key={id} data-field={id} className={cn("rounded border border-bd p-2", edge)}><dt className="text-[0.6875rem] text-muted">{name}</dt><dd className="font-medium">{value}</dd></div>
          ))}
        </dl>
        {file.excl_rule && <p className="text-xs" data-field="rule"><span className="text-muted">{t("file.rule")}</span> <code translate="no" className="font-mono break-all">{file.excl_rule}</code></p>}
        <Buttons repo={repo} volumes={volumes} file={file} />
      </div>
    </Panel>
  );
}

/** What Backblaze's lists say about one file. */
export const showFile = (repo: string, volumes: Volumes, file: FoundFile): void =>
  showPanel((close) => <FileDetails repo={repo} volumes={volumes} file={file} onClose={close} />);
