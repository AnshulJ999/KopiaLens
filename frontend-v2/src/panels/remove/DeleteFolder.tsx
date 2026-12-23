import { useTranslation } from "react-i18next";
import { showPanel } from "@/ui/panel/open";
import { Panel } from "@/ui/panel/Panel";
import { Note } from "@/ui/parts";
import { useSourceName } from "@/data/owners";
import { FolderBody } from "./FolderBody";
import { Go } from "./Go";
import { type FolderDelete, type Scope, useFolderDelete } from "./useFolderDelete";

/** What a delete is about, under its title. */
export function ScopeLine({ d: { scope, repo } }: { d: FolderDelete }) {
  const { t } = useTranslation("remove");
  const sourceName = useSourceName(repo);
  const { prefix, parts, source, filters } = scope;
  const narrowed = prefix !== undefined || parts ? !!(filters?.deleted_only || filters?.over_gb || filters?.ext) : false;
  const paths = parts?.map((p) => p.prefix) ?? [];
  const words = parts ? [paths.slice(0, 3).join("  ·  "), paths.length > 3 && t("more", { count: paths.length - 3 })].filter(Boolean).join(" ")
    : prefix === undefined ? filters?.query ?? "" : [prefix, source && t("inSource", { source: sourceName(source) })].filter(Boolean).join(" · ");
  return <><span translate="no" className="font-mono">{words}</span>{narrowed && ` · ${t("treeFilters")}`}</>;
}

function DeleteFolder({ repo, scope, onClose }: { repo: string; scope: Scope; onClose: () => void }) {
  const { t } = useTranslation("remove");
  const d = useFolderDelete(repo, scope);
  return (
    <Panel id="delete-folder" size="large" title={<span className="truncate">{d.title}</span>} help={t("help.folder")} docs="delete-files#delete-a-folder" subtitle={<ScopeLine d={d} />} onClose={onClose}
      footer={{ start: <Note className="phone:hidden">{t("spaceLater")}</Note>, end: <Go repo={repo} d={d} title={t("ask.files", { count: d.filesTotal })} action={d.action} /> }}>
      <FolderBody d={d} />
    </Panel>
  );
}

/** Deletes a folder, several things, or everything a search matches, from the backups. */
export const showDeleteFolder = (repo: string, scope: Scope): void => showPanel((close) => <DeleteFolder repo={repo} scope={scope} onClose={close} />);
