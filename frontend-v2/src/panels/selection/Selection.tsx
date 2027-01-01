import { queryOptions, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { deleteItems, excludeItems, restoreItems } from "@/actions/changes";
import { openDetails } from "@/actions/files";
import type { Item } from "@/actions/holders";
import { api } from "@/api/client";
import { repoKey } from "@/data/areas";
import { useSourceName } from "@/data/owners";
import { usePermissions } from "@/data/permissions";
import * as format from "@/format/format";
import { copyText } from "@/ui/copy";
import { ItemIcon } from "@/ui/icons/fileIcon";
import { showPanel } from "@/ui/panel/open";
import { Panel } from "@/ui/panel/Panel";
import { Card, Cards, List, ListRow, Section } from "@/ui/panel/parts";
import { Note } from "@/ui/parts";
import { Toolbar } from "@/ui/toolbar/Toolbar";

/** Removing every copy of these files together: what they share counts once. */
const togetherQuery = (repo: string, items: readonly Item[]) => queryOptions({
  queryKey: repoKey("file", repo, "together", items.map((i) => [i.source, i.path])),
  queryFn: async ({ signal }) => {
    const open = items.filter((i) => !i.source).map((i) => i.path);
    const held = open.length ? (await api.post("/api/tree/holders", { repo, full_paths: open }, { signal })).paths : {};
    const files = items.flatMap((i) => { const source = i.source ?? held[i.path]?.[0]?.source; return source ? [{ source, full_path: i.path }] : []; });
    const found = files.length ? await api.post("/api/actions/batch-detail", { repo, files, all_versions: true }, { signal }) : null;
    return found?.found ? found : null;
  },
});

function Selection({ items, filters, onClose }: { items: readonly Item[]; filters: Parameters<typeof deleteItems>[1]; onClose: () => void }) {
  const { t } = useTranslation(["thing", "files", "remove"]);
  const repo = items[0]?.repo ?? "";
  const sourceName = useSourceName(repo);
  const { markedFeatures } = usePermissions(repo);
  const folders = items.filter((i) => i.folder).length;
  const files = items.length - folders;
  // What folders give back takes a walk through them, which the delete does.
  const { data, isFetching } = useQuery({ ...togetherQuery(repo, items), enabled: folders === 0 });
  const added = (of: "size" | "physical") => (items.every((i) => i[of] !== null && i[of] !== undefined) ? items.reduce((sum, i) => sum + (i[of] ?? 0), 0) : null);
  const size = (value: number | null | undefined) => (isFetching ? "…" : value === null || value === undefined ? "—" : format.size(value));
  const sources = new Set(items.flatMap((i) => i.source ?? [])).size;
  const line = [files && t("remove:files", { count: files }), folders && t("remove:folders", { count: folders, shown: format.count(folders) })].filter(Boolean).join(", ") + (sources ? ` · ${t("sources", { count: sources })}` : "");
  return (
    <Panel id="selection" size="wide" title={t("remove:items", { count: items.length })} help={t("help.items")} docs="folder-panel" subtitle={line} onClose={onClose} footer={{
      bar: <Toolbar label={t("tools")} items={[
        { id: "copy", button: t("files:copyPaths", { count: items.length }), look: "quiet", leaves: 1, run: () => copyText(items.map((i) => i.path).join("\n")) },
        { id: "restore", button: t("files:restore"), end: true, leaves: 4, testId: "action-restore", run: () => restoreItems(items) },
        { id: "exclude", button: t("files:exclude"), end: true, leaves: 3, testId: "action-exclude", run: () => void excludeItems(items) },
        { id: "delete", button: t("files:deleteShort"), look: "danger", end: true, testId: "action-delete", pro: markedFeatures.has("remove"), run: () => void deleteItems(items, filters) },
        { id: "both", button: t("files:excludeDelete"), look: "danger", end: true, leaves: 2, testId: "action-exclude-delete", pro: markedFeatures.has("exclude_delete"), run: () => void excludeItems(items, "delete") },
      ]} />,
    }}>
      <div className="space-y-4 p-4">
        <Cards>
          <Card field="logical" name={t("cards.logical")} tip={t("tips.logical")} value={size(data?.logical ?? added("size"))} />
          <Card field="physical-all" name={t(data ? "cards.physicalAll" : "cards.physicalAllApprox")} tip={t(data ? "tips.physicalAll" : "tips.physicalItems")} value={size(data?.physical ?? added("physical"))} />
          <Card field="reclaimable" look="ok" name={t("cards.reclaimable")} tip={`${t("tips.reclaimable")}${folders ? ` ${t("tips.reclaimableFolders")}` : ""}`} value={size(data?.freeable)} />
          <Card field="sources" name={t("remove:cards.sources")} value={sources ? format.count(sources) : "—"} />
        </Cards>
        <Section title={t("selection.items")} count={t("selection.open")}>
          <List whole>
            {items.map((i) => (
              <ListRow key={`${i.source}|${i.path}`} onClick={() => void openDetails(i)}>
                <ItemIcon path={i.path} folder={i.folder} /><span translate="no" className="min-w-0 flex-1 font-mono break-all">{i.path}</span>
                {i.source && <Note className="shrink-0 phone:hidden"><span translate="no">{sourceName(i.source)}</span></Note>}<span className="w-20 shrink-0 text-right text-muted tabular-nums">{i.physical === null || i.physical === undefined ? "—" : format.size(i.physical)}</span>
              </ListRow>
            ))}
          </List>
        </Section>
      </div>
    </Panel>
  );
}

/** Several files and folders in one panel: what they come to, and what can be done with all of them. */
export const showSelection = (items: readonly Item[], filters?: Parameters<typeof deleteItems>[1]): void => showPanel((close) => <Selection items={items} filters={filters} onClose={close} />);
