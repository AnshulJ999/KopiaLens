import { useQuery } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { openThing } from "@/address/panel";
import { openTab } from "@/address/view";
import { sourceOf } from "@/actions/holders";
import { useSourceName } from "@/data/owners";
import * as format from "@/format/format";
import { separatorOf, withoutEnd } from "@/format/paths";
import { savePrefs } from "@/state/prefs";
import { exactly } from "@/state/searchText";
import { cn } from "@/ui/cn";
import { ItemIcon } from "@/ui/icons/fileIcon";
import { notifyFailure } from "@/ui/notice";
import { Card, Cards, FactList, List, ListRow, Pill, Section } from "@/ui/panel/parts";
import { Callout, Note, Segments } from "@/ui/parts";
import { contentsQuery, type FolderAt, type FolderFacts, folderPolicyQuery, folderQuery, folderSpaceQuery, folderVersionsQuery } from "./data";
import { useRulesLine } from "./rules";

const MONTH = 30;
const MOST_LISTED = 500;

export function useFolder(at: FolderAt) {
  const facts = useQuery(folderQuery(at));
  const space = useQuery(folderSpaceQuery(at));
  const { data: folder } = facts;
  return {
    folder, space: space.data, spaceWorking: space.isPending, isLoading: facts.isPending, error: facts.error,
    isMissing: !!folder && !folder.files && !folder.source_count,
    /** The source its policy is read through. */
    main: (folder?.sources.find((s) => s.relation === "covers") ?? folder?.sources[0])?.source ?? "",
    retry: () => { void facts.refetch(); void space.refetch(); },
  };
}
export type FolderView = ReturnType<typeof useFolder>;

const join = (folder: string, name: string) => { const s = separatorOf(folder); const top = withoutEnd(folder); return (top === s ? "" : top) + s + name; };

/** Something in the folder. A file listed without its backup is looked up in the first one that has it. */
async function openInside({ repo, source, path }: FolderAt, child: { child: string; is_folder: boolean; source?: string }): Promise<void> {
  const inside = join(path, child.child);
  if (child.is_folder) return openThing({ kind: "folder", path: inside, source });
  const from = child.source || source || await sourceOf({ repo, path: inside, folder: false, source: null });
  if (from) openThing({ kind: "file", path: inside, source: from });
}

export function FolderCards({ view: { folder, space, spaceWorking, isLoading } }: { view: FolderView }) {
  const { t } = useTranslation(["thing", "files"]);
  const size = (value: number | null | undefined) => (value === null || value === undefined ? "—" : format.size(value));
  // Added up file by file at first; the exact figure counts what they share once.
  const added = folder?.physical;
  const newest = space?.physical_newest;
  const shared = added && newest && added > newest * 1.02 ? added - newest : 0;
  const more = space ? (space.freeable_with_copies ?? space.freeable) - space.freeable : 0;
  return (
    <div className="space-y-2">
      {space?.stale && <Callout>{t("folder.stale", { when: format.moment(space.computed_at) })}</Callout>}
      <Cards five>
        <Card field="logical" name={t("cards.logical")} tip={t("tips.logical")} value={isLoading ? "…" : size(folder?.logical)} />
        <Card field="physical-all" name={t(space || spaceWorking ? "cards.physicalAll" : "cards.physicalAllApprox")} tip={t(space ? "tips.physicalAll" : "tips.physicalAdded")}
          value={spaceWorking ? "…" : size(space?.physical ?? added)} below={space && t("folder.newest", { size: size(newest ?? added) })} />
        <Card field="reclaimable" look="ok" name={t("cards.reclaimable")} tip={[t("tips.reclaimableFolder"), ...(more > 0 ? [t("files:withCopiesTip", { size: size(more) })] : [])].join("\n")}
          value={spaceWorking ? t("folder.working") : size(space?.freeable)} below={more > 0 && t("folder.withCopies", { size: size(more) })} />
        <Card field="shared" name={t("cards.shared")} tip={t("tips.shared")} value={spaceWorking ? "…" : size(space?.shared)} />
        <Card field="files" name={t("cards.files")} value={isLoading ? "…" : format.count(folder?.files ?? 0)} />
      </Cards>
      {shared > 0 && <Note>{t("folder.added", { size: size(added), shared: size(shared) })}</Note>}
    </div>
  );
}

export function FolderHistory({ at, view: { folder, main } }: { at: FolderAt; view: FolderView }) {
  const { t } = useTranslation("thing");
  const rules = useRulesLine(at.repo, main, at.path, true);
  const { data: versions, error } = useQuery(folderVersionsQuery(at));
  if (!folder) return null;
  const month = folder.last_30_days;
  const rows: [string, string][] = [
    [t("history.first"), folder.first_seen ? format.day(folder.first_seen) : "—"],
    [t("history.last"), folder.last_seen ? format.time(folder.last_seen).shown : "—"],
    [t("cards.files"), t("folder.files", { files: format.count(folder.files), deleted: format.count(folder.deleted_files) })],
    [t("history.folderVersions"), error ? t("space.failedShort") : versions ? t("folder.versions", { versions: format.count(versions.folder_versions), count: versions.snapshots, shown: format.count(versions.snapshots) }) : "…"],
    [t("history.fileVersions"), format.count(folder.versions)],
    ...(month ? [[t("history.month"), t("folder.month", { size: format.size(month.bytes), daily: format.size(month.bytes / MONTH) })] as [string, string]] : []),
    [t("history.rules"), main ? rules : "—"],
  ];
  return <Section title={t("history.title")}><FactList rows={rows} /></Section>;
}

export function FolderBiggest({ at, folder }: { at: FolderAt; folder: FolderFacts | undefined }) {
  const { t } = useTranslation(["thing", "files"]);
  if (!folder?.children.length) return null;
  return (
    <Section title={t("folder.biggest")}>
      <List whole>
        {folder.children.map((c) => (
          <ListRow key={c.child} title={t("folder.open", { name: c.child })} onClick={() => void openInside(at, c)}>
            <ItemIcon path={c.child} folder={c.is_folder} /><span className="min-w-0 flex-1 truncate" translate="no">{c.child}</span>
            <span className="shrink-0 text-muted tabular-nums">{format.size(c.physical)} · {t("files:count", { count: c.files, shown: format.count(c.files) })}</span>
          </ListRow>
        ))}
      </List>
    </Section>
  );
}

export function FolderTypes({ at, folder }: { at: FolderAt; folder: FolderFacts | undefined }) {
  const { t } = useTranslation(["thing", "files"]);
  if (!folder?.file_types.length) return null;
  const inSearch = (ext: string) => {
    savePrefs({ search_kind: "files" }).catch(notifyFailure);
    openTab(at.repo, "search", { q: exactly(at.path), ext });
  };
  return (
    <Section title={t("folder.types")}>
      <List whole>
        {folder.file_types.map(({ ext, files, physical }) => (
          <ListRow key={ext ?? "|"} title={ext ? t("folder.typeTip") : undefined} onClick={ext ? () => inSearch(ext) : undefined}>
            <span className="min-w-0 flex-1 truncate font-mono">{ext === null ? t("folder.otherTypes") : ext ? `.${ext}` : t("folder.noType")}</span>
            <span className="shrink-0 text-muted tabular-nums">{format.size(physical)} · {t("files:count", { count: files, shown: format.count(files) })}</span>
          </ListRow>
        ))}
      </List>
    </Section>
  );
}

export function FolderBackedUpBy({ at, view: { folder, main }, policyButton }: { at: FolderAt; view: FolderView; policyButton: (source: string) => ReactNode }) {
  const { t } = useTranslation(["thing", "files"]);
  const sourceName = useSourceName(at.repo);
  const { data: policy } = useQuery(folderPolicyQuery(at.repo, main, at.path));
  if (!folder) return null;
  const { covers, sub_policies: subs, sources, multi_source: several, max_overlap: overlap } = folder;
  return (
    <Section title={t("backedUpBy")} count={t("sources", { count: covers })}>
      <Note>{subs ? t("folder.coversAnd", { covers: t("folder.covers", { count: covers }), subs: t("folder.subPolicies", { count: subs }) }) : t("folder.coversOnly", { covers: t("folder.covers", { count: covers }) })}</Note>
      <ul className="space-y-1">
        {sources.map((s) => (
          <li key={s.source} className="flex items-center gap-2 rounded-md border border-bd p-1.5">
            <div className="min-w-0 flex-1">
              <p className="flex items-center gap-1.5 text-xs"><span className="truncate" translate="no">{sourceName(s.source)}</span><Pill tone={s.relation === "covers" ? "ok" : undefined}>{t(s.relation === "covers" ? "folder.isCovering" : "folder.isInside")}</Pill></p>
              <Note>{s.policy ? t("folder.policy", { schedule: s.policy.schedule, retention: s.policy.retention }) : t("folder.noPolicy")}</Note>
            </div>
            <Note className="shrink-0 text-right tabular-nums">{format.size(s.physical)}<br />{t("files:count", { count: s.files, shown: format.count(s.files) })}</Note>
            {policyButton(s.source)}
          </li>
        ))}
      </ul>
      {several && <Callout>{t("folder.several", { count: covers })}</Callout>}
      {overlap > 1 && !several && <Note>{t("folder.overlap", { count: overlap })}</Note>}
      {!!policy?.ignore.length && <Note>{t("folder.ignoreHere")} <span className="font-mono" translate="no">{policy.ignore.join("  ·  ")}</span></Note>}
    </Section>
  );
}

export function FolderContents({ at }: { at: FolderAt }) {
  const { t } = useTranslation(["thing", "files"]);
  const { data, error } = useQuery(contentsQuery(at));
  const [order, setOrder] = useState<"folders" | "largest">("folders");
  const rows = order === "largest" ? data?.toSorted((a, b) => b.physical - a.physical) : data;
  const folders = data?.filter((r) => r.is_folder).length ?? 0;
  const files = (data?.length ?? 0) - folders;
  const head = "px-2 py-1 font-medium";
  const figure = "px-2 py-1 text-right tabular-nums";
  return (
    <Section title={t("folder.inside")} count={data && `${t("folder.folders", { count: folders, shown: format.count(folders) })} · ${t("files:count", { count: files, shown: format.count(files) })}`}
      actions={<Segments value={order} label={t("folder.order")} onChoose={setOrder} choices={[{ id: "folders", label: t("folder.foldersFirst") }, { id: "largest", label: t("folder.largestFirst") }]} />}>
      {error ? <Callout>{error.message}</Callout> : !rows ? <Note>{t("loading")}</Note> : (
        <div className="overflow-x-auto rounded-md border border-bd">
          <table className="w-full text-xs">
            <thead><tr className="text-muted">
              <th className={cn(head, "text-left")}>{t("columns.name")}</th><th className={cn(head, "text-right")} title={t("tips.physical")}>{t("cards.physical")}</th><th className={cn(head, "text-right")}>{t("cards.files")}</th>
              <th className={cn(head, "text-right phone:hidden")}>{t("history.versions")}</th><th className={cn(head, "text-left phone:hidden")}>{t("history.last")}</th>
            </tr></thead>
            <tbody>
              {rows.map((r) => (
                <tr key={r.child} className="border-t border-bd-soft even:bg-surface2 hover:bg-hover">
                  <td className="p-0">
                    <button type="button" onClick={() => void openInside(at, r)} className="flex w-full items-center gap-1.5 px-2 py-1 text-left break-all touch:min-h-11">
                      <ItemIcon path={r.child} folder={r.is_folder} /><span translate="no">{r.child}</span>{!r.is_folder && r.deleted_files > 0 && <Pill>{t("folder.deletedFromDisk")}</Pill>}
                    </button>
                  </td>
                  <td className={figure}>{format.size(r.physical)}</td><td className={figure}>{format.count(r.files)}</td>
                  <td className={cn(figure, "phone:hidden")}>{format.count(r.versions)}</td><td className="px-2 py-1 whitespace-nowrap phone:hidden">{r.last_seen ? format.time(r.last_seen).shown : "—"}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      {(data?.length ?? 0) >= MOST_LISTED && <Note>{t("folder.firstShown", { shown: format.count(MOST_LISTED) })}</Note>}
    </Section>
  );
}
