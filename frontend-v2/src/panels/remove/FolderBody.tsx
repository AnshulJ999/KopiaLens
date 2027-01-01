import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { useSourceName } from "@/data/owners";
import { shortNameNow } from "@/data/repoNames";
import { aboutOf, exportName } from "@/format/exportName";
import * as format from "@/format/format";
import { nameOf } from "@/format/paths";
import { DryRunBar } from "@/panels/dryRun/DryRun";
import { FullListButton, showFullList } from "@/panels/list/FullList";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { download } from "@/ui/download";
import { notify, notifyFailure } from "@/ui/notice";
import { Card, Cards, List, ListRow, Section } from "@/ui/panel/parts";
import { Callout, Input, Named, Note, Segments } from "@/ui/parts";
import { proAllows, ProMark } from "@/ui/pro";
import { Kept, matchesTable } from "./FilesBody";
import { CountRow, PathRow } from "./parts";
import { allExtras, type FolderDelete, type FolderPlan } from "./useFolderDelete";

const SMALL = "h-5.5";
const LARGEST = [100, 500, 1000];
const MORE = 100;

/** Files outside what was picked that go too, folded away under what is said about them. */
function Extras({ d, plan }: { d: FolderDelete; plan: FolderPlan }) {
  const { t } = useTranslation("remove");
  const sourceName = useSourceName(d.repo);
  if (!d.extra) return null;
  const kind = d.byName ? "filename" : "content";
  const listed = (d.byName ? plan.filename_extra : plan.content_extra) ?? [];
  const title = t(d.byName ? "extra.names" : "extra.copies");
  const all = () => showFullList({
    title, spec: matchesTable, name: d.byName ? "same-named-files" : "identical-copies", about: aboutOf([d.scope.prefix ?? d.scope.parts?.[0]?.prefix ?? "search"]),
    load: async () => (await allExtras(d.body, kind)).map((f) => ({
      full_path: f.full_path, tag: t(d.byName ? "sameName" : "identical"), sources: sourceName(f.source) + (f.sources.length > 1 ? ` +${f.sources.length - 1}` : ""), deleted: t(f.in_latest ? "yes" : "deletedShort"), size: f.size,
    })),
  });
  return (
    <div>
      <Callout>{t(d.byName ? "extra.namesGo" : "extra.copiesGo", { count: d.extra, shown: format.count(d.extra) })}{d.everywhere ? ` ${t("extra.whole")}` : ""}</Callout>
      <details className="mt-1">
        <summary className="cursor-pointer text-xs text-muted select-none">
          {title} ({listed.length < d.extra ? t("firstOf", { shown: format.count(listed.length), total: format.count(d.extra) }) : format.count(listed.length)}) <span className="ml-2 inline-block align-middle"><FullListButton shown={listed.length} total={d.extra} onClick={all} /></span>
        </summary>
        <List className="mt-1 max-h-40">{listed.map((f) => <PathRow key={`${f.source}|${f.full_path}`} repo={d.repo} path={f.full_path} source={f.source} sources={f.sources} deleted={!f.in_latest} size={format.size(f.size ?? 0)} />)}</List>
      </details>
    </div>
  );
}

/** What gets removed: the biggest files, or the same by folder or type. */
function Goes({ d, plan }: { d: FolderDelete; plan: FolderPlan }) {
  const { t } = useTranslation("remove");
  const [view, setView] = useState<"files" | "folders" | "types">("files");
  const [shown, setShown] = useState(MORE);
  if (!plan.preview.length) return null;
  const { folders, types, folder_count: allFolders } = plan.breakdown;
  const listed = plan.preview.slice(0, shown);
  const total = t("files", { count: plan.file_count });
  const count = view === "folders" ? (allFolders > folders.length ? t("view.biggestFolders", { shown: format.count(folders.length), total: format.count(allFolders) }) : t("folders", { count: folders.length, shown: format.count(folders.length) }))
    : view === "types" ? t("view.typeCount", { count: types.length })
      : listed.length < plan.file_count ? t("view.someFirst", { shown: format.count(listed.length), total }) : t("view.allFirst", { total });
  const save = async () => {
    if (!proAllows("remove", d.repo)) return;
    try {
      const { content, rows } = await api.post("/api/actions/remove-list", d.body);
      const name = exportName("delete-list", { about: d.scope.prefix ?? "", repo: shortNameNow(d.repo) });
      download(name, content, "text/csv");
      notify(t("listSaved", { name, count: rows }));
    } catch (error) { notifyFailure(error); }
  };
  return (
    <Section title={t("goes")} count={count} actions={(
      <>
        <Segments label={t("goes")} value={view} onChoose={setView} choices={[{ id: "files", label: t("view.files") }, { id: "folders", label: t("view.folders") }, { id: "types", label: t("view.types") }]} />
        <Button look="quiet" className={SMALL} title={t("saveListTip")} onClick={() => void save()}>{t("saveList")} <ProMark feature="remove" repo={d.repo} /></Button>
      </>
    )}>
      <List className="max-h-60">
        {view === "files" && listed.map((f) => <PathRow key={`${f.source}|${f.full_path}`} repo={d.repo} path={f.full_path} size={format.size(f.physical ?? 0)} {...(plan.sources_scope.length > 1 && { source: f.source, sources: f.sources })} />)}
        {view === "folders" && folders.map((f) => <CountRow key={`${f.direct}|${f.folder}`} tip={f.folder} name={f.direct ? t("view.directly", { folder: nameOf(f.folder) || f.folder }) : f.folder} files={f.files} physical={f.physical} />)}
        {view === "types" && types.map((f) => <CountRow key={f.ext} name={f.ext ? `.${f.ext}` : t("view.noType")} files={f.files} physical={f.physical} />)}
      </List>
      {view === "files" && listed.length < plan.preview.length && <div><Button look="quiet" className={SMALL} onClick={() => setShown(shown + MORE)}>{t("view.more", { count: MORE })}</Button></div>}
      {view === "files" && listed.length === plan.preview.length && plan.file_count > listed.length && <Note>{t("view.restInList", { shown: format.count(listed.length), total })}</Note>}
    </Section>
  );
}

function Choices({ d }: { d: FolderDelete }) {
  const { t } = useTranslation("remove");
  const frees = (by: FolderDelete["by"]) => {
    const value = !d.frees || d.waiting ? null : by === d.by ? d.frees.freeable : d.frees.alt_freeable;
    return value === null || value === undefined ? "" : ` · ${format.size(value)}`;
  };
  const own = d.largest && !LARGEST.includes(d.largest) ? String(d.largest) : "";
  return (
    <div className="flex flex-wrap items-end gap-4">
      <Named label={t("match.label")}>
        <Segments label={t("match.label")} data-testid="delete-by" value={d.by} onChoose={d.setBy}
          choices={[{ id: "object-id", label: t("match.content") + frees("object-id"), tip: t("match.contentHere") }, { id: "filename", label: t("match.name") + frees("filename"), tip: t("match.namesHere") }]} />
      </Named>
      <Named label={t("versions.label")} tip={d.byName ? t("versions.byNameTip") : undefined}>
        <Segments label={t("versions.label")} data-testid="delete-versions" title={d.byName ? t("versions.byNameTip") : undefined} value={d.everyVersion ? "all" : "newest"} onChoose={(id) => d.setAllVersions(id === "all")}
          choices={[{ id: "all", label: t("versions.all") }, { id: "newest", label: t("versions.newest"), off: d.byName }]} />
      </Named>
      <Named label={t("in.label")}>
        <Segments label={t("in.label")} data-testid="delete-in" value={d.everywhere ? "every" : "these"} onChoose={(id) => d.setEverywhere(id === "every")}
          choices={[{ id: "these", label: t("in.these") }, { id: "every", label: t("in.every"), tip: t("in.slow") }]} />
      </Named>
      {!d.scope.parts && (
        <Named label={t("largest.label")} tip={t("largest.tip")}>
          <span className="flex items-center gap-2">
            <Segments label={t("largest.label")} data-testid="delete-largest" value={own ? "own" : String(d.largest)} onChoose={(id) => d.setLargest(Number(id) || 0)}
              choices={[{ id: "0", label: t("largest.all") }, ...LARGEST.map((n) => ({ id: String(n), label: t("largest.some", { shown: format.count(n) }) }))]} />
            <Input key={own} type="number" min={1} defaultValue={own} placeholder={t("largest.own")} aria-label={t("largest.ownLabel")} className="h-6.5 w-20 text-xs"
              onBlur={(e) => { if (e.target.value !== own) d.setLargest(Number(e.target.value) || 0); }} onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); }} />
          </span>
        </Named>
      )}
    </div>
  );
}

/** Everything about deleting a folder, or a search's matches, but its buttons. */
export function FolderBody({ d }: { d: FolderDelete }) {
  const { t } = useTranslation(["remove", "common", "thing"]);
  const sourceName = useSourceName(d.repo);
  const { plan, frees } = d;
  const [saved, setSaved] = useState("");
  const saveScript = async () => {
    if (!proAllows("remove", d.repo)) return;
    try {
      const { filename, content, batches } = await api.post("/api/actions/remove-bat", d.body);
      download(filename, content, "text/plain");
      setSaved(filename);
      notify(t("scriptSaved", { name: filename, count: batches }));
    } catch (error) { notifyFailure(error); }
  };
  const extraLogical = (d.byName ? plan?.filename_extra_logical : plan?.content_extra_logical) ?? 0;
  return (
    <div className="space-y-4 p-4">
      <Choices d={d} />
      {d.error && <Callout role="alert" className="flex items-center gap-3">{t("cantCheck", { reason: d.error.message })}<Button className={SMALL} onClick={d.again}>{t("common:tryAgain")}</Button></Callout>}
      {!plan && !d.error && <Note>{t("checking")}</Note>}
      {plan && !d.error && (
        <div className={cn("space-y-4", d.waiting && "kl-waiting")} aria-busy={d.waiting}>
          <Cards>
            <Card field="files" name={t("cards.files")} value={format.count(d.filesTotal)} />
            <Card field="versions" name={t(d.byName ? "cards.names" : "cards.versions")} value={format.count(d.byName ? plan.name_count : plan.object_count)} />
            <Card field="reclaimable" look="ok" name={t("reclaimable")} tip={t("reclaimableTip")} value={frees?.freeable !== undefined ? `${frees.capped ? "≥ " : ""}${format.size(frees.freeable)}` : d.freesWorking || d.waiting ? "…" : "—"} />
            <Card field="sources" name={t("cards.sources")} value={d.everywhere ? t("all") : format.count(plan.sources_scope.length)} />
          </Cards>
          <Note>
            <span title={t("thing:tips.logical")}>{t("sizes.logical", { size: format.size(plan.logical + extraLogical) })}</span> · <span title={t("thing:tips.physical")}>{t("sizes.physical", { size: format.size(d.physical) })}</span>{!!frees?.shared && ` · ${t("sharedWith", { size: format.size(frees.shared) })}`}
            {!frees && !d.freesWorking && !d.waiting && plan.file_count > 0 && <Button look="quiet" className={cn(SMALL, "ml-2")} onClick={d.askFrees}>{t("workOut")}</Button>}
          </Note>
          {d.share !== null && <Note>{t("largest.share", { files: t("files", { count: plan.file_count }), size: format.size(plan.physical), percent: d.share, all: t("files", { count: plan.total_file_count }), allSize: format.size(plan.total_physical) })}</Note>}
          {plan.capped && !d.largest && <Callout data-testid="delete-capped">{t("largest.capped", { shown: format.count(plan.file_count), total: format.count(plan.total_file_count) })}</Callout>}
          {d.everywhere && <Callout>{t("everywhereNote")}</Callout>}
          {!d.everywhere && plan.breakdown.sources.length > 0 && (
            <Section title={t("cards.sources")} count={t("sources", { count: plan.breakdown.sources.length })}>
              <List>{plan.breakdown.sources.map((s) => <CountRow key={s.source} tip={s.source} name={sourceName(s.source)} files={s.files} physical={s.physical} />)}</List>
            </Section>
          )}
          {d.scope.parts && (
            <Section title={t("picked")} count={t("items", { count: d.scope.parts.length })}>
              <List className="max-h-28">
                {d.scope.parts.map((p) => <ListRow key={`${p.source}|${p.prefix}`}><span translate="no" className="min-w-0 flex-1 font-mono break-all">{p.prefix}</span><Note className="shrink-0">{p.source ? sourceName(p.source) : t("everyHolding")}</Note></ListRow>)}
              </List>
            </Section>
          )}
          <Extras d={d} plan={plan} />
          {d.byName && !!frees?.kept_count && <Kept repo={d.repo} kept={frees.kept ?? 0} files={frees.kept_files ?? []} count={frees.kept_count} />}
          {plan.file_count === 0 && <Note>{t("nothing")}</Note>}
          <Goes d={d} plan={plan} />
          <DryRunBar dry={d.dry} repo={d.repo} job={d.job} feature="remove" command={plan.commit} shown={[plan.dry_run && `# ${t("dry.run")}`, plan.dry_run, plan.commit && `# ${t("command.commit")}`, plan.commit].filter(Boolean).join("\n")}>
            <Button look="quiet" title={t("scriptTip")} disabled={!d.job} onClick={() => void saveScript()}>{t("saveScript")} <ProMark feature="remove" repo={d.repo} /></Button>
          </DryRunBar>
          {saved && <Note>{t("downloaded", { name: saved })}</Note>}
        </div>
      )}
    </div>
  );
}
