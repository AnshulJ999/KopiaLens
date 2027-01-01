import { useTranslation } from "react-i18next";
import { useSourceName } from "@/data/owners";
import * as format from "@/format/format";
import { aboutOf } from "@/format/exportName";
import { DryRunBar } from "@/panels/dryRun/DryRun";
import { FullListButton, showFullList } from "@/panels/list/FullList";
import { Card, Cards, List, ListRow, Pill, Section } from "@/ui/panel/parts";
import { Callout, Check, Named, Note, Segments } from "@/ui/parts";
import { cn } from "@/ui/cn";
import type { TableSpec } from "@/ui/table/columns";
import { KeptFor, PathRow } from "./parts";
import { allMatches, type FilesDelete, type FilesPlan, type SnapshotsPlan } from "./useFilesDelete";

interface MatchRow { full_path: string; tag: string; sources: string; deleted: string; size: number | null }
export const matchesTable: TableSpec<MatchRow> = {
  id: "list-delete", rowId: (r) => `${r.sources}|${r.full_path}`, sort: { column: "size", descending: true }, select: "one", empty: "table:nothing", actions: [],
  columns: [
    { id: "full_path", title: "remove:columns.path", grows: true, min: 20, max: 90, card: "title", cell: { kind: "name", value: (r) => r.full_path, folder: () => false } },
    { id: "tag", title: "remove:columns.match", card: "note", cell: { kind: "text", value: (r) => r.tag } },
    { id: "sources", title: "remove:columns.sources", max: 24, card: "note", cell: { kind: "text", value: (r) => r.sources } },
    { id: "on_disk", title: "remove:columns.onDisk", cell: { kind: "text", value: (r) => r.deleted } },
    { id: "size", title: "remove:columns.size", card: "value", min: 5.5, cell: { kind: "size", value: (r) => r.size } },
  ],
};

export function Kept({ repo, kept, files, count }: { repo: string; kept: number; files: NonNullable<NonNullable<FilesDelete["stats"]>["kept_files"]>; count: number }) {
  const { t } = useTranslation("remove");
  return (
    <Section title={t("kept.title")} count={t("kept.count", { count, size: format.size(kept) })}>
      <List>{files.map((f) => <PathRow key={`${f.source}|${f.full_path}`} repo={repo} path={f.full_path} source={f.source} sources={f.sources} size={format.size(f.size ?? 0)} />)}</List>
    </Section>
  );
}

function Removal({ d, plan }: { d: FilesDelete; plan: FilesPlan }) {
  const { t } = useTranslation("remove");
  const sourceName = useSourceName(d.repo);
  const tag = (m: { selected: boolean }) => (m.selected ? undefined : t(d.by === "filename" ? "sameName" : "identical"));
  const all = () => showFullList({
    title: t("goes"), spec: matchesTable, name: "delete-plan", about: aboutOf(d.files.map((f) => f.full_path)),
    load: async () => (await allMatches(d.repo, d.files, d.choice)).map((m): MatchRow => ({
      full_path: m.full_path, tag: tag(m) ?? "", sources: sourceName(m.source) + (m.sources.length > 1 ? ` +${m.sources.length - 1}` : ""), deleted: t(m.in_latest ? "yes" : "deletedShort"), size: m.size,
    })),
  });
  return (
    <>
      <Cards five>
        <Card field="files" name={t("cards.files")} value={format.count(plan.match_total)} />
        <Card field="others" look={plan.other_count ? "warn" : "plain"} name={t(d.by === "filename" ? "cards.sameName" : "cards.copies")} tip={t(d.by === "filename" ? "cards.sameNameTip" : "cards.copiesTip")} value={format.count(plan.other_count)} />
        <Card field="versions" name={t("cards.versions")} value={format.count(plan.versions)} />
        <Card field="reclaimable" look="ok" name={t("reclaimable")} tip={t("reclaimableTip")} value={d.stats ? format.size(d.stats.freeable) : d.statsWorking || d.waiting ? "…" : "—"} />
        <Card field="sources" name={t("cards.sources")} value={format.count(plan.scope.length)} />
      </Cards>
      {d.callout && <Callout>{d.callout}</Callout>}
      <Section title={t("goes")} count={plan.capped ? t("firstOf", { shown: format.count(plan.matches.length), total: format.count(plan.match_total) }) : t("paths", { count: plan.matches.length })}
        actions={<FullListButton shown={plan.matches.length} total={plan.match_total} onClick={all} />}>
        <List className="max-h-55">
          {plan.matches.map((m) => <PathRow key={`${m.source}|${m.full_path}`} repo={d.repo} path={m.full_path} source={m.source} sources={m.sources} mark={tag(m)} deleted={!m.in_latest} size={format.size(m.size ?? 0)} />)}
          {!plan.matches.length && <ListRow className="text-muted">{t("noMatch")}</ListRow>}
        </List>
      </Section>
      {d.by === "filename" && !!d.stats?.kept_count && <Kept repo={d.repo} kept={d.stats.kept ?? 0} files={d.stats.kept_files ?? []} count={d.stats.kept_count} />}
    </>
  );
}

/** The snapshots a delete takes, newest first. */
export function SnapshotRows({ repo, snapshots }: { repo: string; snapshots: SnapshotsPlan["snapshots"] }) {
  const { t } = useTranslation("remove");
  const sourceName = useSourceName(repo);
  return (
    <>
      {snapshots.map((s) => (
        <ListRow key={s.snapshot_id || `${s.source}|${s.start_time}`} className="phone:flex-wrap">
          <span className="w-38 shrink-0 tabular-nums">{format.time(s.start_time).shown}</span><span translate="no" className="min-w-0 flex-1 font-mono break-all phone:order-last phone:basis-full">{sourceName(s.source)}</span>
          {s.pinned && <Pill tone="warn">{t("pinned")}</Pill>}
          {s.retention.length > 0 && <KeptFor rules={s.retention} />}
          {s.paths.length > 1 && <Note className="shrink-0">{t("paths", { count: s.paths.length })}</Note>}
          {s.snapshot_id && <Note className="shrink-0 font-mono">{s.snapshot_id.slice(0, 8)}</Note>}
        </ListRow>
      ))}
    </>
  );
}

function Snapshots({ d, plan }: { d: FilesDelete; plan: SnapshotsPlan }) {
  const { t } = useTranslation("remove");
  return (
    <>
      <Cards>
        <Card field="snapshots" name={t("cards.snapshots")} value={format.count(plan.snapshots.length)} />
        <Card field="pinned" look={plan.pinned_count ? "warn" : "plain"} name={t("cards.pinned")} value={format.count(plan.pinned_count)} />
        <Card field="retained" look={plan.retained_count ? "warn" : "plain"} name={t("cards.retained")} tip={t("cards.retainedTip")} value={format.count(plan.retained_count)} />
        <Card field="sources" name={t("cards.sources")} value={format.count(d.sources.length)} />
      </Cards>
      <Callout>{d.callout}</Callout>
      {plan.capped && <Callout>{t("tooManyCopies")}</Callout>}
      <Section title={t("snapshotsGone")} count={t("newestFirst", { shown: format.count(plan.snapshots.length) })}>
        <List className="max-h-55">
          <SnapshotRows repo={d.repo} snapshots={plan.snapshots} />
          {!plan.snapshots.length && <ListRow className="text-muted">{t("noSnapshot")}</ListRow>}
        </List>
      </Section>
    </>
  );
}

/** Everything about deleting picked files but its buttons. */
export function FilesBody({ d }: { d: FilesDelete }) {
  const { t } = useTranslation("remove");
  const sourceName = useSourceName(d.repo);
  const frees = (by: FilesDelete["by"]) => {
    const value = !d.stats || d.waiting ? null : by === d.by ? d.stats.freeable : d.stats.alt_freeable;
    return value === null ? "" : ` · ${format.size(value)}`;
  };
  return (
    <div className="space-y-4 p-4">
      {d.files.length > 1 && <List className="max-h-24">{d.files.map((f) => <PathRow key={`${f.source}|${f.full_path}`} repo={d.repo} path={f.full_path} source={f.source} />)}</List>}
      <div className="flex flex-wrap items-end gap-4">
        <Named label={t("how.label")}>
          <Segments label={t("how.label")} data-testid="delete-method" value={d.method} onChoose={d.setMethod}
            choices={[{ id: "remove", label: t("how.remove"), tip: t("how.removeTip") }, { id: "snapshots", label: t("how.snapshots"), tip: t("how.snapshotsTip") }]} />
        </Named>
        {d.method === "remove" && (
          <Named label={t("match.label")}>
            <Segments label={t("match.label")} data-testid="delete-by" value={d.by} onChoose={d.setBy}
              choices={[{ id: "object-id", label: t("match.content") + frees("object-id"), tip: t("match.contentTip") }, { id: "filename", label: t("match.name") + frees("filename"), tip: t("match.nameTip") }]} />
          </Named>
        )}
        {d.candidates.length > 1 && (
          <Named label={t("in.label")}>
            <Segments label={t("in.label")} data-testid="delete-in" value={d.every ? "every" : "these"} onChoose={(id) => d.setEvery(id === "every")}
              choices={[{ id: "these", label: t("in.these") }, { id: "every", label: t("in.every"), tip: t("in.everyTip") }]} />
          </Named>
        )}
        {d.method === "snapshots" && <Check title={t("copiesTooTip")} checked={d.copies} onChange={(e) => d.setCopies(e.target.checked)}>{t("copiesToo")}</Check>}
      </div>
      {d.error && <Callout role="alert">{d.error.message}</Callout>}
      {!d.plan && !d.error && <Note>{t("checking")}</Note>}
      {d.plan && !d.error && (
        <div className={cn("space-y-4", d.waiting && "kl-waiting")} aria-busy={d.waiting}>
          {!d.every && d.candidates.length > 1 && (
            <Section title={t("cards.sources")} count={t("ticked", { count: d.plan.scope.length, all: d.candidates.length })}>
              <List>
                {d.candidates.map((s) => (
                  <li key={s} className="border-b border-bd last:border-b-0 even:bg-surface2">
                    <Check checked={d.isTicked(s)} onChange={() => d.tick(s)} className="cursor-pointer px-2 py-1">
                      <span translate="no" className="min-w-0 flex-1 font-mono break-all">{sourceName(s)}</span><Pill tone={d.holds(s) ? "ok" : undefined} tip={t(d.holds(s) ? "holdsTip" : "sameContentTip")}>{t(d.holds(s) ? "holds" : "sameContent")}</Pill>
                    </Check>
                  </li>
                ))}
              </List>
            </Section>
          )}
          {d.removal && <Removal d={d} plan={d.removal} />}
          {d.snapshots && <Snapshots d={d} plan={d.snapshots} />}
          <DryRunBar dry={d.dry} repo={d.repo} job={d.job} feature={d.feature} command={d.command} />
        </div>
      )}
    </div>
  );
}
