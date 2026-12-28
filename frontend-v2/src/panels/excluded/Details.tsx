import { queryOptions, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { appKey } from "@/data/areas";
import { useSourceName } from "@/data/owners";
import * as format from "@/format/format";
import { showExclude } from "@/panels/exclude/Exclude";
import { showPolicyFor } from "@/panels/policy/PolicyPanel";
import { useLeftOutBy } from "@/panels/thing/rules";
import type { Row } from "@/screens/excluded/table";
import { Button } from "@/ui/Button";
import { copyText } from "@/ui/copy";
import { ItemIcon } from "@/ui/icons/fileIcon";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Card, Cards, FactList, Section } from "@/ui/panel/parts";
import { Note } from "@/ui/parts";
import { showBackUp } from "./BackUp";

const PARTS = ["backed", "changed", "new", "left_out", "missed", "nowhere", "repository"] as const;
/** Nothing of these is missing from a backup. */
const FINE: readonly Row["status"][] = ["drive", "backed", "empty", "repository", "counting", "not_counted", "other_disk"];

type Why = Answer<"/api/excluded/why", "get">;
const whyQuery = ({ path, folder, drive }: Row) => queryOptions({
  queryKey: appKey("why-not-backed-up", drive, path),
  queryFn: ({ signal }) => api.get("/api/excluded/why", { query: { path, is_folder: folder, ...(drive && { drive }) }, signal }),
});

function CloseButton() {
  const { t } = useTranslation("common");
  return <Button onClick={useClosePanel()}>{t("close")}</Button>;
}

/** What one repository says: for each source above it, the rule that leaves it out. */
function InRepo({ found: { repo, name, sources }, row }: { found: Why["repos"][number]; row: Row }) {
  const { t } = useTranslation("excluded");
  const leftOutBy = useLeftOutBy(repo);
  const sourceName = useSourceName(repo);
  return (
    <Section title={name ?? repo} data-testid={`why-${repo}`} actions={!row.computer && <Button look="quiet" onClick={() => showPolicyFor(repo, null, row.backupPath)}>{t("why.openPolicy")}</Button>}>
      {sources.map(({ source, why }) => <p key={source} className="text-xs break-words">{why ? leftOutBy(why) : `${sourceName(source)}: ${t(row.limit ? `why.${row.limit}` : "why.noRule")}`}</p>)}
    </Section>
  );
}

function Reasons({ row }: { row: Row }) {
  const { t } = useTranslation(["excluded", "drives"]);
  const { data, error } = useQuery(whyQuery(row));
  if (error) return <Note role="alert" className="text-danger">{t("excluded:why.failed", { reason: error.message })}</Note>;
  if (!data) return <Note aria-live="polite">…</Note>;
  const unread = data.without.map((w) => w.name ?? w.repo);
  const covering = data.repos.filter((r) => r.sources.length);
  return (
    <>
      {covering.length ? covering.map((found) => <InRepo key={found.repo} found={found} row={row} />) : <p className="text-xs">{t(row.folder ? "excluded:why.none" : "excluded:why.noneFile")}</p>}
      {row.state === "missed" && <Note>{t("excluded:why.missedAbout")}</Note>}
      {unread.length > 0 && <Note className="text-warn">{t("drives:without.rules", { names: unread.join(", ") })}</Note>}
    </>
  );
}

function Details({ repo, row, onClose }: { repo: string; row: Row; onClose: () => void }) {
  const { t } = useTranslation(["excluded", "files"]);
  const actions = (
    <>
      {!row.computer && <Button onClick={() => showBackUp(row.path)}>{t("excluded:actions.backUp")}</Button>}
      {!row.computer && row.status !== "drive" && <Button onClick={() => showExclude(repo, [{ path: row.backupPath, folder: row.folder, source: null }])}>{t("files:exclude")}</Button>}
      <Button look="quiet" onClick={() => copyText(row.path)}>{t("files:copyPath")}</Button>
    </>
  );
  const parts = PARTS.flatMap((state) => { const [files, bytes] = row.states?.[state] ?? [0, 0]; return files ? [[t(`excluded:details.state.${state}`), t("excluded:details.partOf", { count: files, files: format.count(files), size: format.size(bytes) })] as const] : []; });
  const hasReasons = (row.states !== undefined || row.state !== null) && !FINE.includes(row.status);
  return (
    <Panel id="excluded-details" size="medium" title={<><ItemIcon path={row.name} folder={row.folder} /><span translate="no" className="truncate">{row.name}</span></>}
      subtitle={<span translate="no" className="font-mono">{row.path}</span>} onClose={onClose} footer={{ start: actions, end: <CloseButton /> }}>
      <div className="space-y-4 p-4">
        <Cards three>
          <Card field="total" name={t("excluded:columns.total")} value={row.unknown ? t(`excluded:unknown.${row.unknown}`) : format.size(row.total)} />
          <Card field="backed" look="ok" name={t("excluded:details.backed")} value={format.size(row.backed)} />
          <Card field="excluded" look={row.excluded ? "danger" : "plain"} name={t("excluded:columns.excluded")} value={format.size(row.excluded)} />
          <Card field="share" name={t("excluded:details.share")} value={row.share === null ? "—" : `${format.fixed(row.share, 1)}%`} />
          <Card field="files" name={t("excluded:details.files")} value={`${format.count(row.files)} / ${format.count(row.excludedFiles)}`} />
          <Card field="repo" name={t("excluded:details.repo")} value={row.repos || "—"} />
        </Cards>
        {row.folder && parts.length > 0 && <Section title={t("excluded:details.parts")} data-testid="excluded-parts"><FactList rows={parts} /></Section>}
        {hasReasons && <div data-testid="excluded-why" className="space-y-3"><Reasons row={row} /></div>}
      </div>
    </Panel>
  );
}

/** One line of Excluded with its figures large, what it is made of, and why it isn't backed up. */
export const showExcludedDetails = (repo: string, row: Row): void => showPanel((close) => <Details repo={repo} row={row} onClose={close} />);
