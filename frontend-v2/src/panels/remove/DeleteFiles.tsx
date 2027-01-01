import { useTranslation } from "react-i18next";
import { showPanel } from "@/ui/panel/open";
import { Panel } from "@/ui/panel/Panel";
import { Note } from "@/ui/parts";
import { FilesBody } from "./FilesBody";
import { Go } from "./Go";
import { type FilesOptions, type PickedFile, useFilesDelete } from "./useFilesDelete";

export const PathLine = ({ paths }: { paths: readonly string[] }) => {
  const { t } = useTranslation("remove");
  return <span translate="no" className="font-mono">{paths.length > 1 ? t("andMore", { path: paths[0] ?? "", count: paths.length - 1 }) : paths[0]}</span>;
};

function DeleteFiles({ repo, files, options, onClose }: { repo: string; files: readonly PickedFile[]; options: FilesOptions; onClose: () => void }) {
  const { t } = useTranslation("remove");
  const d = useFilesDelete(repo, files, options);
  const title = d.method === "remove" ? t("ask.remove", { what: d.title }) : t("ask.snapshots", { count: d.snapshots?.snapshots.length ?? 0 });
  return (
    <Panel id="delete-files" size="large" title={<span className="truncate">{t("title.files", { what: d.title })}</span>} help={t("help.files")} docs="delete-files" subtitle={<PathLine paths={files.map((f) => f.full_path)} />} onClose={onClose}
      footer={{ start: <Note className="phone:hidden">{t("spaceLater")}</Note>, end: <Go repo={repo} d={d} title={title} action={d.action} /> }}>
      <FilesBody d={d} />
    </Panel>
  );
}

/** Deletes files from the backups: takes them out of their snapshots, or deletes the snapshots. */
export const showDeleteFiles = (repo: string, files: readonly PickedFile[], options: FilesOptions = {}): void =>
  showPanel((close) => <DeleteFiles repo={repo} files={files} options={options} onClose={close} />);
