import { keepPreviousData, queryOptions, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { PickedSnapshot } from "@/actions/snapshots";
import { api } from "@/api/client";
import { repoKey } from "@/data/areas";
import { letGo } from "@/data/picks";
import * as format from "@/format/format";
import { DryRunBar } from "@/panels/dryRun/DryRun";
import { type DeleteJob, useDryRun } from "@/panels/dryRun/useDryRun";
import type { Deletion } from "@/panels/remove/deletion";
import { SnapshotRows } from "@/panels/remove/FilesBody";
import { Go } from "@/panels/remove/Go";
import { cn } from "@/ui/cn";
import { showPanel } from "@/ui/panel/open";
import { Panel } from "@/ui/panel/Panel";
import { Card, Cards, List, ListRow, Section } from "@/ui/panel/parts";
import { Callout, Note, Segments } from "@/ui/parts";

/** What deleting all of them together gives back, which is more than their own figures added up. */
const spaceQuery = (repo: string, ids: readonly string[]) => queryOptions({
  queryKey: repoKey("snapshots", repo, "set-reclaim", ids),
  queryFn: ({ signal }) => api.post("/api/snapshots/set-reclaim", { repo, snapshot_ids: [...ids] }, { signal }),
});
const commandsQuery = (repo: string, ids: readonly string[]) => queryOptions({
  queryKey: repoKey("snapshots", repo, "delete-commands", ids),
  queryFn: ({ signal }) => api.post("/api/actions/snapshot-delete", { repo, snapshot_ids: [...ids] }, { signal }),
  staleTime: Infinity,
});
const LISTED = 40;
const filesQuery = (repo: string, ids: readonly string[], precise: boolean) => queryOptions({
  queryKey: repoKey("snapshots", repo, "delete-preview", ids, precise),
  queryFn: ({ signal }) => api.get("/api/snapshots/delete-preview", { query: { repo, ids: ids.join(","), precise: precise ? 1 : 0, limit: LISTED }, signal }),
  placeholderData: keepPreviousData,
});

interface Which {
  /** Each has a newer copy beside it. The server keeps one whose newer copy is gone by the time it is to be deleted. */
  haveNewer?: boolean;
}

function useDeletion(repo: string, rows: readonly PickedSnapshot[], { haveNewer }: Which) {
  const { t } = useTranslation(["remove", "snapshots"]);
  const ids = rows.map((r) => r.id);
  const count = rows.length;
  const { data: commands, refetch } = useQuery(commandsQuery(repo, ids));
  const { data: space, isPending } = useQuery(spaceQuery(repo, ids));
  const own = rows.reduce((sum, r) => sum + (r.reclaimable ?? 0), 0);
  const frees = isPending ? null : space?.reclaim ?? own;
  // A snapshot newer than the index has no figure of its own, and what it holds is counted as nothing.
  const uncounted = rows.filter((r) => r.reclaimable === null).length;
  const isLow = !isPending && uncounted > 0 && (!frees || uncounted < count);
  const freed = frees === null ? "…" : !isLow ? format.size(frees) : frees ? t("snapshots:delete.atLeast", { size: format.size(frees) }) : t("snapshots:delete.notKnown");
  const pinned = rows.filter((r) => r.pins?.length).length;
  const retained = rows.filter((r) => r.retention.length).length;
  const sources = [...new Map(rows.map((r) => [r.source, r.sourceName]))];
  const newestFirst = rows.toSorted((a, b) => b.start_time.localeCompare(a.start_time));
  const [newest, oldest] = [newestFirst[0], newestFirst.at(-1)];
  const span = newest && oldest ? t("remove:facts.span", { count, from: format.day(oldest.start_time), to: format.day(newest.start_time) }) : String(count);
  const job: DeleteJob = { kind: "snapshot_delete", params: { snapshot_ids: ids, ...(haveNewer && { beside_newer: true }) } };
  const deletion: Deletion = {
    job, dry: useDryRun(repo, ids.join(" ")), sources: sources.map(([source]) => source), command: commands?.commands ?? "", again: () => void refetch(), started: () => letGo(repo),
    label: t("remove:snapshots", { count }), name: t("remove:snapshots", { count }),
    what: [t("remove:facts.snapshots"), span],
    facts: [
      [t("snapshots:facts.source", { count: sources.length }), sources.map(([, name]) => name).join(", ")],
      [t("remove:reclaimable"), isLow && !frees ? freed : t("remove:afterMaintenance", { size: isLow ? freed : format.size(frees ?? own) })],
      [t("remove:facts.kept"), t("remove:facts.keptAs", { pinned, retained })],
    ],
    callout: pinned || retained ? t("snapshots:delete.chosen") : "",
    note: t("snapshots:delete.others"),
  };
  const nameOf = new Map(sources);
  const bare = ([["bare", false], ["bareStopped", true]] as const).flatMap(([text, isStopped]) => {
    const some = (space?.bare ?? []).filter((b) => b.stopped > 0 === isStopped);
    return some.length ? [t(`snapshots:delete.${text}`, { count: some.length, folders: some.map((b) => nameOf.get(b.source) ?? b.source).join(", ") })] : [];
  });
  return { deletion, newestFirst, sources, pinned, retained, freed, isLow, isExact: space ? space.exact : null, isPending, bare };
}

function BiggestFiles({ repo, ids }: { repo: string; ids: readonly string[] }) {
  const { t } = useTranslation("snapshots");
  const [precise, setPrecise] = useState(false);
  const { data, error, isFetching, isPlaceholderData } = useQuery(filesQuery(repo, ids, precise));
  const note = isFetching ? "working" : !precise ? "fastNote" : data?.exact === false ? "boundNote" : null;
  return (
    <Section title={t("files.title")} count={t(precise ? "files.accurate" : "files.new")}
      actions={<Segments label={t("files.title")} data-testid="delete-files-mode" value={precise ? "precise" : "fast"} onChoose={(id) => setPrecise(id === "precise")}
        choices={[{ id: "fast", label: t("files.fast"), tip: t("files.fastTip") }, { id: "precise", label: t("files.precise"), tip: t("files.preciseTip") }]} />}>
      {note && <Note aria-live="polite">{t(`files.${note}`)}</Note>}
      <List className={cn("max-h-48", isPlaceholderData && "kl-waiting")} data-testid="delete-files">
        {data?.files.map((f) => (
          <ListRow key={`${f.source ?? ""}|${f.full_path}`}><span translate="no" className="min-w-0 flex-1 font-mono break-all">{f.full_path}</span><span className="w-18 shrink-0 text-right text-muted tabular-nums">{format.size(f.size ?? 0)}</span></ListRow>
        ))}
        {error ? <ListRow className="text-danger">{t("files.failed")}</ListRow> : data && !data.files.length && <ListRow className="text-muted">{t("files.none")}</ListRow>}
      </List>
    </Section>
  );
}

function DeleteSnapshots({ repo, rows, which, onClose }: { repo: string; rows: readonly PickedSnapshot[]; which: Which; onClose: () => void }) {
  const { t } = useTranslation(["remove", "snapshots"]);
  const count = rows.length;
  const { deletion: d, newestFirst, sources, pinned, retained, freed, isLow, isExact, isPending, bare } = useDeletion(repo, rows, which);
  const spaceNote = isPending ? "working" : isLow ? "low" : isExact === null ? "sum" : isExact ? null : "estimate";
  return (
    <Panel id="delete-snapshots" size="large" title={t("remove:deleteSnapshots", { count })} help={t("snapshots:delete.help")} docs="delete-snapshots" subtitle={<span translate="no">{sources.map(([, name]) => name).join(" · ")}</span>} onClose={onClose}
      footer={{ start: <Note className="phone:hidden">{t("remove:spaceLater")} {t("snapshots:delete.others")}</Note>, end: <Go repo={repo} d={d} title={t("remove:ask.snapshots", { count })} action={t("remove:deleteSnapshots", { count })} /> }}>
      <div className="space-y-4 p-4">
        <Cards>
          <Card field="snapshots" name={t("remove:cards.snapshots")} value={format.count(count)} />
          <Card field="reclaimable" look="ok" name={t("remove:reclaimable")} tip={t("remove:reclaimableTip")} value={freed} />
          <Card field="pinned" look={pinned ? "warn" : "plain"} name={t("remove:cards.pinned")} value={format.count(pinned)} />
          <Card field="retained" look={retained ? "warn" : "plain"} name={t("remove:cards.retained")} tip={t("remove:cards.retainedTip")} value={format.count(retained)} />
        </Cards>
        {spaceNote && <Note aria-live="polite">{t(`snapshots:delete.${spaceNote}`)}</Note>}
        {bare.map((line) => <Callout key={line} data-testid="delete-bare">{line}</Callout>)}
        {(pinned > 0 || retained > 0) && <Callout>{t("snapshots:delete.chosenToo")}</Callout>}
        <Section title={t("remove:snapshotsGone")} count={t("remove:newestFirst", { shown: format.count(count) })}>
          <List className="max-h-38">
            <SnapshotRows repo={repo} snapshots={newestFirst.map((r) => ({ snapshot_id: r.id, source: r.source, start_time: r.start_time, pinned: !!r.pins?.length, retention: r.retention, paths: [] }))} />
          </List>
        </Section>
        <BiggestFiles repo={repo} ids={rows.map((r) => r.id)} />
        <DryRunBar dry={d.dry} repo={repo} job={d.job} {...(d.command && { command: d.command })} />
      </div>
    </Panel>
  );
}

function show(rows: readonly PickedSnapshot[], which: Which): void {
  const [first] = rows;
  if (first) showPanel((close) => <DeleteSnapshots repo={first.repo} rows={rows} which={which} onClose={close} />);
}
/** Deletes whole snapshots, after showing what that takes and what it gives back. */
export const showDeleteSnapshots = (rows: readonly PickedSnapshot[]): void => show(rows, {});
/** The same for old copies that came back beside their newer ones. */
export const showDeleteOldCopies = (rows: readonly PickedSnapshot[]): void => show(rows, { haveNewer: true });
