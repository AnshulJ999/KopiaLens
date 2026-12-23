import { useQuery } from "@tanstack/react-query";
import { Trans, useTranslation } from "react-i18next";
import { downloadItem, mountItem } from "@/actions/fetchFile";
import { openThing } from "@/address/panel";
import { api } from "@/api/client";
import { appQuery } from "@/data/app";
import { hostQuery } from "@/data/host";
import { folderOf, useSourceName } from "@/data/owners";
import * as format from "@/format/format";
import { nameOf, separatorOf, withoutEnd } from "@/format/paths";
import { FullListButton, showFullList } from "@/panels/list/FullList";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { Card, Cards, FactList, List, ListRow, Pill, Section } from "@/ui/panel/parts";
import { Note } from "@/ui/parts";
import type { TableSpec } from "@/ui/table/columns";
import { type Breakdown, breakdownQuery, type FileAt, type FileFacts, fileQuery, type FileVersion, inBackblazeQuery, onDiskQuery, versionsQuery } from "./data";
import { useRulesLine } from "./rules";

const DAY = 86_400_000;
const SMALL = "h-5.5";

/** Everything the file's panel shows that comes at once. */
export function useFile(at: FileAt) {
  const facts = useQuery(fileQuery(at));
  const listed = useQuery(versionsQuery(at));
  const file = facts.data?.found ? facts.data : undefined;
  const versions = listed.data?.versions ?? [];
  return {
    file, versions, contents: listed.data?.contents ?? 1,
    // Copies at other paths. The same path in nested backups isn't one.
    copies: Math.max(0, (file?.instances ?? 1) - 1),
    isLoading: facts.isPending || listed.isPending,
    error: facts.error ?? listed.error,
    isMissing: facts.data?.found === false && !!listed.data && !versions.length,
    retry: () => { void facts.refetch(); void listed.refetch(); },
  };
}
export type FileView = ReturnType<typeof useFile>;

export function FileCards({ view: { file, versions, copies, isLoading } }: { view: FileView }) {
  const { t } = useTranslation("thing");
  const size = (value: number | undefined) => (isLoading ? "…" : value === undefined ? "—" : format.size(value));
  const holders = file?.holders.length ?? 0;
  const line = () => {
    if (!file || !versions.length || copies) return null;
    const values = { size: format.size(file.physical_all_versions), frees: format.size(file.freeable), count: versions.length, shown: format.count(versions.length) };
    return <Note>{t("versionsLine", values)}</Note>;
  };
  return (
    <div className="space-y-2">
      <Cards>
        <Card field="logical" name={t("cards.logical")} tip={t("tips.logical")} value={size(file?.logical)} />
        <Card field="physical" name={t("cards.physical")} tip={t("tips.physical")} value={size(file?.physical)} />
        <Card field="reclaimable" look="ok" name={t("cards.reclaimable")} tip={[t("tips.reclaimableOwn"), ...(holders > 1 ? [t("tips.reclaimableHolders", { count: holders })] : [])].join(" ")} value={size(file?.freeable)} />
        <Card field="physical-all" name={t("cards.physicalAll")} tip={t("tips.physicalAll")} value={size(file?.physical_all_versions)} />
      </Cards>
      {line()}
      {copies > 0 && file && (
        <Note>
          {t("copies.keepIt", { count: copies, shown: format.count(copies) })}{" "}
          <Trans t={t} i18nKey="copies.allFree" values={{ size: format.size(file.reclaim_everywhere) }} components={{ b: <b className="text-ok" /> }} />
        </Note>
      )}
    </div>
  );
}

function useDiskLine(at: FileAt, newest: FileVersion | undefined): string | null {
  const { t } = useTranslation("thing");
  const { data, error } = useQuery(onDiskQuery(at));
  if (data?.checked === false) return null;
  if (error || data?.error || data?.exists === null) return t("disk.failed");
  if (!data) return "…";
  if (!data.exists) return t("disk.deleted");
  if (!newest) return t("disk.there");
  const sameTime = !newest.mtime || !data.mtime || Math.abs(format.toDate(data.mtime).getTime() - format.toDate(newest.mtime).getTime()) < 2000;
  if (data.size === newest.size && sameTime) return t("disk.unchanged");
  return t("disk.changed", { size: format.size(data.size ?? 0), when: data.mtime ? format.moment(data.mtime) : "" });
}

function useBackblazeLine(path: string): string | null {
  const { t } = useTranslation("thing");
  const { data: has = false } = useQuery({ ...appQuery, select: (s) => s.repos.some((r) => r.kind === "backblaze") });
  const { data, error } = useQuery(inBackblazeQuery(path, has));
  if (!has) return null;
  if (error) return t("disk.failed");
  if (!data) return "…";
  if (!data.found) return t("backblaze.no");
  return data.excluded ? data.rule ? t("backblaze.leftOutBy", { rule: data.rule }) : t("backblaze.leftOut") : t("backblaze.yes");
}

export function FileHistory({ at, view: { file, versions, contents, copies } }: { at: FileAt; view: FileView }) {
  const { t } = useTranslation("thing");
  const rules = useRulesLine(at.repo, at.source, at.path, false);
  const [newest, oldest] = [versions[0], versions.at(-1)];
  const disk = useDiskLine(at, newest);
  const backblaze = useBackblazeLine(at.path);
  if (!newest || !oldest) return null;
  const days = Math.max(1, Math.round((format.toDate(newest.start_time).getTime() - format.toDate(oldest.start_time).getTime()) / DAY));
  const changes = contents - 1;
  const rows: [string, string][] = [
    [t("history.first"), format.day(oldest.start_time)],
    [t("history.changed"), format.time(newest.start_time).shown],
    [t("history.changes"), changes <= 0 ? t("history.unchanged") : t("history.changedTimes", { times: t("history.times", { count: changes }), days: t("history.days", { count: days }) })],
    [t("history.versions"), format.count(versions.length)],
    [t("history.copies"), copies ? t("copies.elsewhere", { count: copies, shown: format.count(copies) }) : t("copies.none")],
    [t("history.rules"), rules],
    [t("history.compression"), file?.logical ? t("history.stored", { stored: format.size(file.physical), real: format.size(file.logical), percent: Math.round((file.physical / file.logical) * 100) }) : "—"],
    ...(disk === null ? [] : [[t("history.disk"), disk] as [string, string]]),
    ...(backblaze === null ? [] : [["Backblaze", backblaze] as [string, string]]),
  ];
  return <Section title={t("history.title")}><FactList rows={rows} /></Section>;
}

/** Every backup that has this exact path. */
export function FileHolders({ at, file }: { at: FileAt; file: FileFacts | undefined }) {
  const { t } = useTranslation("thing");
  const sourceName = useSourceName(at.repo);
  const holders = file?.holders.length ? file.holders : [at.source];
  return (
    <Section title={t("backedUpBy")} count={t("sources", { count: holders.length })}>
      {holders.length > 1 && <Note>{t("storedInAll", { count: holders.length })}</Note>}
      <List className="max-h-24">
        {holders.map((h) => (
          <ListRow key={h} onClick={h === at.source ? undefined : () => openThing({ kind: "file", path: at.path, source: h })}>
            <span className="min-w-0 flex-1 truncate font-mono" translate="no">{sourceName(h)}</span>{h === at.source && <Pill tone="ok">{t("thisView")}</Pill>}
          </ListRow>
        ))}
      </List>
    </Section>
  );
}

const KEY = { ok: "bg-ok", warn: "bg-warn", accent: "bg-accent", rest: "bg-faint" } as const;

/** What a file's stored data is shared with, and so what deleting it would give back. */
export function FileBreakdown({ at }: { at: FileAt }) {
  const { t } = useTranslation("thing");
  const { data, error } = useQuery(breakdownQuery(at));
  const found = data?.found ? data : undefined;
  return (
    <Section title={t("space.title")} count={found && t("space.all", { size: format.size(found.all_versions) })}>
      {error ? <Note>{t("space.failed")}</Note> : !data ? <Note>{t("space.working")}</Note> : found && <Split of={found} />}
    </Section>
  );
}

function Split({ of: b }: { of: Breakdown }) {
  const { t } = useTranslation("thing");
  const parts = [
    { key: "ok", bytes: b.frees, name: t("cards.reclaimable") }, { key: "warn", bytes: b.shared.bytes, name: t("space.others") },
    { key: "accent", bytes: b.copies.bytes, name: t("space.copies") }, { key: "rest", bytes: b.unmatched, name: t("space.unknown") },
  ] as const;
  const named = parts.filter((p) => p.bytes > 0).map((p) => ({ ...p, name: `${p.name} ${format.size(p.bytes)}` }));
  const line = (key: keyof typeof KEY, name: string, bytes: number, tip?: string) => (
    <ListRow title={tip}><span className={cn("size-2 shrink-0 rounded-xs", KEY[key])} /><span className="flex-1">{name}</span><span className="tabular-nums">{format.size(bytes)}</span></ListRow>
  );
  const more = b.shared.count - b.shared.files.length;
  return (
    <div className="space-y-2">
      {b.all_versions > 0 && (
        // The list under it says the same in words.
        <div aria-hidden className="flex h-2 overflow-hidden rounded-full bg-bd">
          {named.map((p) => <span key={p.key} title={p.name} className={KEY[p.key]} style={{ width: `${(p.bytes / b.all_versions) * 100}%` }} />)}
        </div>
      )}
      <List whole>
        {line("ok", t("cards.reclaimable"), b.frees)}
        {b.shared.bytes > 0 && line("warn", t("space.sharedWith", { count: b.shared.count, shown: format.count(b.shared.count) }), b.shared.bytes)}
        {b.shared.files.map((f) => (
          <ListRow key={`${f.source}|${f.full_path}`} title={t("openFile")} className="pl-6 text-muted" onClick={() => openThing({ kind: "file", path: f.full_path, source: f.source })}>
            <span className="min-w-0 flex-1 break-all" translate="no">{f.full_path}</span><span title={t("space.sharedTip")} className="tabular-nums">{format.size(f.bytes)}</span>
          </ListRow>
        ))}
        {more > 0 && <ListRow className="pl-6 text-muted">{t("space.more", { count: more, shown: format.count(more) })}</ListRow>}
        {b.copies.bytes > 0 && line("accent", t("space.copiesAt", { count: b.copies.count, shown: format.count(b.copies.count) }), b.copies.bytes)}
        {b.unmatched > 0 && line("rest", t("space.unmatched"), b.unmatched, t("space.unmatchedTip"))}
      </List>
      {b.together && <Note><Trans t={t} i18nKey="space.together" count={b.together.files} values={{ size: format.size(b.together.frees), shown: format.count(b.together.files) }} components={{ b: <b className="text-ok" /> }} /></Note>}
    </div>
  );
}

/** The newest version's pieces, and which of them only this file uses. */
export function FileChunks({ at, file }: { at: FileAt; file: FileFacts | undefined }) {
  const { t } = useTranslation("thing");
  const { data } = useQuery(breakdownQuery(at));
  if (!file?.chunks.length) return null;
  const tipOf = (cid: string, exclusive: boolean): string => {
    if (exclusive) return t("chunks.onlyThis");
    const use = data?.found ? data.pieces[cid] : undefined;
    if (!use) return t("chunks.other");
    const names = use.files.map((f) => { const s = separatorOf(f); return withoutEnd(f).split(s).slice(-2).join(s); });
    const shown = names.slice(0, 3).join(", ") + (names.length > 3 ? ", …" : "");
    return [names.length === 1 ? t("chunks.alsoOne", { file: shown }) : names.length ? t("chunks.alsoSome", { count: names.length, files: shown }) : "", use.copy ? t("chunks.copy") : ""].filter(Boolean).join("\n");
  };
  return (
    <Section title={t("chunks.title")} count={t("chunks.total", { total: format.count(file.chunk_count) })}>
      <List>
        {file.chunks.map((c) => (
          <ListRow key={c.cid}>
            <span className="font-mono text-muted">{c.cid.slice(0, 16)}</span><span className="flex-1 tabular-nums">{format.size(c.packed)}</span>
            <Pill tone={c.exclusive ? "ok" : undefined} tip={tipOf(c.cid, c.exclusive)}>{t(c.exclusive ? "chunks.exclusive" : "chunks.shared")}</Pill>
          </ListRow>
        ))}
      </List>
    </Section>
  );
}

interface CopyRow {
  source: string;
  full_path: string;
}
const copiesTable: TableSpec<CopyRow> = {
  id: "list-copies", rowId: (r) => `${r.source}|${r.full_path}`, sort: { column: "full_path", descending: false }, select: "one", empty: "table:nothing", actions: [],
  columns: [
    { id: "source", title: "thing:columns.source", max: 24, card: "note", cell: { kind: "path", value: (r) => r.source } },
    { id: "full_path", title: "thing:columns.path", grows: true, min: 20, max: 90, card: "title", cell: { kind: "name", value: (r) => r.full_path, folder: () => false } },
  ],
};

/** The same content at other paths. */
export function FileCopies({ at, view: { file, copies }, action }: { at: FileAt; view: FileView; action?: React.ReactNode }) {
  const { t } = useTranslation("thing");
  const sourceName = useSourceName(at.repo);
  if (!file || !copies) return null;
  // A copy that several backups hold has its rows together.
  const listed = file.other_paths.toSorted((a, b) => a.full_path.localeCompare(b.full_path) || a.source.localeCompare(b.source));
  const all = () => showFullList({
    title: t("copies.title"), spec: copiesTable, name: "identical-copies", about: nameOf(at.path),
    load: async () => {
      const whole = listed.length < copies ? await api.get("/api/search/detail", { query: { repo: at.repo, source: at.source, full_path: at.path, others_cap: 1_000_000 } }) : file;
      return (whole.found ? whole.other_paths : []).map((o) => ({ source: folderOf(o.source), full_path: o.full_path }));
    },
  });
  const count = [t("copies.paths", { count: copies, shown: format.count(copies) }), t("copies.backups", { count: file.locations }), ...(listed.length < copies ? [t("copies.firstListed", { shown: format.count(listed.length) })] : [])].join(" · ");
  return (
    <Section title={t("copies.title")} count={count} actions={<FullListButton shown={listed.length} total={copies} onClick={all} />}>
      <List>
        {listed.map((o) => (
          <ListRow key={`${o.source}|${o.full_path}`} title={t("openFile")} onClick={() => openThing({ kind: "file", path: o.full_path, source: o.source })}>
            <span className="min-w-0 flex-1 truncate font-mono" translate="no">{o.full_path}</span><span className="max-w-[40%] truncate text-muted phone:hidden" translate="no">{sourceName(o.source)}</span>
          </ListRow>
        ))}
      </List>
      <div className="flex items-center gap-2"><Note className="flex-1"><Trans t={t} i18nKey="copies.allFree" values={{ size: format.size(file.reclaim_everywhere) }} components={{ b: <b className="text-ok" /> }} /></Note>{action}</div>
    </Section>
  );
}

const BARS = 200;

/** How the size changed over the versions, the oldest first. */
export function VersionSizes({ versions }: { versions: readonly FileVersion[] }) {
  const { t } = useTranslation("thing");
  if (versions.length < 2) return null;
  const shown = versions.slice(0, BARS).toReversed();
  const largest = Math.max(1, ...shown.map((v) => v.size ?? 0));
  return (
    <Section title={t("versions.sizes")} count={t(versions.length > BARS ? "versions.newestShown" : "versions.allShown", { count: shown.length })}>
      <div className="flex h-11 items-end gap-px overflow-hidden border-b border-bd">
        {shown.map((v, i) => (
          <span key={`${v.snapshot_id}|${v.start_time}`} title={`${format.size(v.size ?? 0)} · ${format.moment(v.start_time)}`} className={cn("min-w-0.5 flex-1", i === shown.length - 1 ? "bg-accent" : "bg-faint")}
            style={{ height: `${Math.max(3, Math.round(((v.size ?? 0) / largest) * 100))}%` }} />
        ))}
      </div>
    </Section>
  );
}

/** Every version, with what can be done with one. */
export function FileVersions({ at, versions, whole, actions, onRestore }: {
  at: FileAt; versions: readonly FileVersion[]; whole?: boolean; actions?: React.ReactNode; onRestore?: (version: FileVersion) => void;
}) {
  const { t } = useTranslation("thing");
  const { data: host } = useQuery(hostQuery);
  if (!versions.length) return null;
  const item = (v: FileVersion) => ({ repo: at.repo, path: at.path, folder: false, source: at.source, snapshot: v.snapshot_id });
  return (
    <Section title={t("versions.title")} count={t("versions.newestFirst", { shown: format.count(versions.length) })} actions={actions}>
      <List whole={!!whole}>
        {versions.map((v) => (
          <ListRow key={`${v.snapshot_id}|${v.start_time}`} className="[content-visibility:auto] phone:flex-wrap">
            <span className="w-34 shrink-0 tabular-nums">{format.time(v.start_time).shown}</span><span className="flex-1 text-muted tabular-nums">{format.size(v.size ?? 0)}</span>
            <Button look="quiet" className={SMALL} title={host?.can_open ? t("versions.mountOpenTip", { app: host.file_manager ?? "" }) : t("versions.mountTip")} onClick={() => void mountItem(item(v))}>{t("mount")}</Button>
            <Button look="quiet" className={SMALL} title={t("versions.downloadTip")} onClick={() => void downloadItem(item(v), { content: v.content_id })}>{t("download")}</Button>
            {onRestore && <Button look="quiet" className={SMALL} title={t("versions.restoreTip")} onClick={() => onRestore(v)}>{t("restore")}</Button>}
          </ListRow>
        ))}
      </List>
    </Section>
  );
}
