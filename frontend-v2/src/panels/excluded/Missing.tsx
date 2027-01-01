import { CaretRight, FolderOpen } from "@phosphor-icons/react";
import { keepPreviousData, queryOptions, useQuery } from "@tanstack/react-query";
import { type ReactNode, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Action } from "@/actions/action";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { repoKey } from "@/data/areas";
import { runsHere } from "@/data/backups";
import { reloadExcluded } from "@/data/drives";
import { engineQuery } from "@/data/engine";
import { folderOf } from "@/data/owners";
import { usePermissions, useWhyOffIn } from "@/data/permissions";
import * as format from "@/format/format";
import { parentOf, separatorOf } from "@/format/paths";
import { showExclude } from "@/panels/exclude/Exclude";
import { startJob } from "@/panels/job/job";
import { openLocation } from "@/screens/excluded/data";
import { isSame } from "@/screens/newbackup/choices";
import { useRoom } from "@/screens/newbackup/parts/Warnings";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { notify, notifyFailure } from "@/ui/notice";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Callout, Note, Segments } from "@/ui/parts";
import { NOTHING, type TableSpec } from "@/ui/table/columns";
import { Table } from "@/ui/table/Table";

/** A backed-up folder whose last backup lacks files that should be in it. */
type Group = Answer<"/api/drives/missing", "get">["groups"][number];
type File = Answer<"/api/drives/missing/files", "get">["files"][number];
type Sum = readonly [files: number, bytes: number];

const groupsQuery = (repo: string) => queryOptions({ queryKey: repoKey("excluded", repo, "missing"), queryFn: ({ signal }) => api.get("/api/drives/missing", { signal }) });
const filesQuery = (repo: string, of: Pick<Group, "drive" | "repo" | "source"> | null, aside: boolean) => queryOptions({
  queryKey: repoKey("excluded", repo, "missing-files", of?.drive, of?.repo, of?.source, aside),
  queryFn: ({ signal }) => api.get("/api/drives/missing/files", { query: { ...(of && { drive: of.drive, repo: of.repo, source: of.source }), aside }, signal }),
  placeholderData: keepPreviousData,
});

const keyOf = ({ drive, repo, source }: Pick<Group, "drive" | "repo" | "source">): string => `${drive}|${repo}|${source}`;
/** The path as the backups have it, which is another one where a drive is backed up from elsewhere. */
const inBackup = ({ path, source }: File, group: Group | undefined): string =>
  (!group || isSame(group.path, folderOf(source)) ? path : folderOf(source) + path.slice(group.path.length));

/** What is picked in a folder: all of it, or some files by their paths. */
type Picked = ReadonlyMap<string, "all" | ReadonlyMap<string, File>>;
const NONE: Picked = new Map();

/** A rule for each file, looked up one by one: more at once would be a policy nobody can read. */
const MOST_RULES = 200;
const FIRST = 5;
const MORE = 200;

const COLUMNS = "grid items-center gap-x-3.5 px-3 grid-cols-[minmax(0,1fr)_4.5rem_5.5rem_5.5rem_22rem] phone:grid-cols-[minmax(0,1fr)_auto]";
const FIGURE = "text-right tabular-nums";

function Why({ group: { why, last } }: { group: Group }) {
  const { t } = useTranslation("excluded");
  if (!why) return <span className="text-muted">{last ? t("missing.why.none", { when: format.day(last) }) : ""}</span>;
  const says = why.kind === "stopped" ? t(why.last ? "missing.why.stoppedSince" : "missing.why.stoppedAlways", { when: format.day(why.start), last: why.last ? format.day(why.last) : "" })
    : why.kind === "removed" ? t("missing.why.removed", { when: format.day(why.start) }) : t("missing.why.skipped", { count: why.files, shown: format.count(why.files) });
  return <span className="flex min-w-0 items-center gap-1.5" title={says}><span className={cn("kl-pill", why.kind === "stopped" && "kl-warn", why.kind === "skipped" && "kl-danger")}>{t(`missing.kind.${why.kind}`)}</span><span className="truncate">{says}</span></span>;
}

function Tick({ is, onChange, label }: { is: boolean | "some"; onChange: () => void; label: string }) {
  return <input type="checkbox" aria-label={label} checked={is === true} ref={(box) => { if (box) box.indeterminate = is === "some"; }} onChange={onChange} className="shrink-0" />;
}

function Files({ repo, group, aside, picked, onPick }: { repo: string; group: Group; aside: boolean; picked: "all" | ReadonlyMap<string, File> | undefined; onPick: (to: "all" | ReadonlyMap<string, File>) => void }) {
  const { t } = useTranslation(["excluded", "files"]);
  const [shown, setShown] = useState(FIRST);
  const { data, error } = useQuery(filesQuery(repo, group, aside));
  if (error) return <Callout danger role="alert" className="m-2">{error.message}</Callout>;
  if (!data) return <Note aria-live="polite" className="py-1.5 pl-13">{t("excluded:missing.reading")}</Note>;
  const toggle = (file: File) => {
    const now = new Map(picked === "all" ? data.files.map((f) => [f.path, f]) : picked);
    if (!now.delete(file.path)) now.set(file.path, file);
    onPick(now);
  };
  const start = group.path.endsWith(separatorOf(group.path)) ? group.path.length : group.path.length + 1;
  const rest = data.files.length - shown;
  return (
    <>
      {data.files.slice(0, shown).map((f) => {
        const isOn = picked === "all" || !!picked?.has(f.path);
        return (
          <label key={f.path} data-testid="missing-file" className={cn(COLUMNS, "cursor-pointer border-t border-bd-soft py-1 text-xs phone:py-2", isOn ? "bg-sel" : "bg-surface2")}>
            <span className="flex min-w-0 items-center gap-2 pl-5"><Tick is={isOn} onChange={() => toggle(f)} label={f.path} /><span translate="no" title={f.path} className="truncate">{f.path.slice(start)}</span></span>
            <span className="phone:hidden" />
            <span className={FIGURE}>{format.size(f.bytes)}</span>
            <span className={cn(FIGURE, "phone:hidden", f.backblaze === false && "font-medium text-danger")}>{f.backblaze === null ? "" : t(f.backblaze ? "excluded:missing.yes" : "excluded:missing.no")}</span>
            <span className="truncate text-muted phone:hidden">{f.changed ? t("excluded:missing.changed", { when: format.day(f.changed) }) : ""}</span>
          </label>
        );
      })}
      {(rest > 0 || data.count > data.files.length) && (
        <div className="border-t border-bd-soft bg-surface2 py-1.5 pl-13 text-xs text-muted">
          {rest > 0 ? <button type="button" className="tap underline underline-offset-2 hover:text-fg" onClick={() => setShown(shown + MORE)}>{t("excluded:missing.more", { count: data.count - shown, shown: format.count(data.count - shown) })}</button>
            : t("excluded:missing.biggest", { shown: format.count(data.files.length) })}
        </div>
      )}
    </>
  );
}

function Folder({ repo, group, aside, hasBackblaze, picked, onPick }: { repo: string; group: Group; aside: boolean; hasBackblaze: boolean; picked: Picked; onPick: (to: "all" | ReadonlyMap<string, File>) => void }) {
  const { t } = useTranslation("excluded");
  const [isOpen, setIsOpen] = useState(false);
  const mine = picked.get(keyOf(group));
  const [files, bytes] = aside ? group.aside : [group.files, group.bytes];
  const theirs = group.backblaze?.[0] ?? 0;
  const isAll = mine === "all" || (!!mine && mine.size === files);
  return (
    <li data-testid="missing-folder" className="border-t border-bd-soft first:border-t-0">
      <div className={cn(COLUMNS, "py-1.5 text-xs phone:gap-y-1", isAll && "bg-sel")}>
        <span className="flex min-w-0 items-center gap-2">
          <Tick is={isAll || (mine?.size ? "some" : false)} onChange={() => onPick(isAll ? new Map() : "all")} label={group.path} />
          <button type="button" aria-expanded={isOpen} className="tap flex min-w-0 items-center gap-1.5 text-left font-medium" onClick={() => setIsOpen(!isOpen)}>
            <CaretRight size={11} weight="bold" className={cn("shrink-0 text-muted transition-transform", isOpen && "rotate-90")} /><span translate="no" title={group.path} className="truncate">{group.path}</span>
            {group.computer && <span className="shrink-0 font-normal text-muted">{group.computer}</span>}
          </button>
        </span>
        <span className={cn(FIGURE, "phone:hidden")}>{format.count(files)}</span>
        <span className={FIGURE}>{format.size(bytes)}</span>
        <span className={cn(FIGURE, "phone:hidden")}>{!hasBackblaze || aside ? "" : group.backblaze === null ? "–" : theirs === files ? t("missing.all") : theirs ? t("missing.some", { some: format.count(theirs), count: files, shown: format.count(files) }) : t("missing.none")}</span>
        <span className="min-w-0 phone:col-span-2"><Why group={group} /></span>
      </div>
      {isOpen && <Files repo={repo} group={group} aside={aside} picked={mine} onPick={onPick} />}
    </li>
  );
}

function Folders({ repo, groups, aside, picked, onPick }: { repo: string; groups: readonly Group[]; aside: boolean; picked: Picked; onPick: (key: string, to: "all" | ReadonlyMap<string, File>) => void }) {
  const { t } = useTranslation("excluded");
  const hasBackblaze = groups.some((g) => g.backblaze !== null);
  if (!groups.length) return <Note className="py-6 text-center">{t(aside ? "missing.noneAside" : "missing.nothing")}</Note>;
  return (
    <div className="flex min-h-0 flex-col overflow-hidden rounded-md border border-bd">
      <div className={cn(COLUMNS, "border-b border-bd bg-head py-1.5 text-xs font-semibold phone:hidden")}>
        <span>{t("missing.folder")}</span><span className="text-right">{t("columns.files")}</span><span className="text-right">{t("then.columns.size")}</span>
        <span className="text-right">{hasBackblaze && !aside ? t("missing.inBackblaze") : ""}</span><span>{t("columns.why")}</span>
      </div>
      <ul data-testid="missing-folders" className="min-h-0 overflow-y-auto">
        {groups.map((g) => <Folder key={keyOf(g)} repo={repo} group={g} aside={aside} hasBackblaze={hasBackblaze} picked={picked} onPick={(to) => onPick(keyOf(g), to)} />)}
      </ul>
    </div>
  );
}

function fileTable(repo: string, close: () => void): TableSpec<File> {
  const show = (f: File) => { close(); openLocation(repo, parentOf(f.path) ?? f.path, f.computer ? f.drive : ""); };
  const open: Action<File> = { id: "show-in-excluded", icon: FolderOpen, label: () => ({ key: "excluded:unsaved.show" }), applies: (rows) => rows.length === 1, run: ([f]) => f && show(f) };
  return {
    id: "missing-files", rowId: (f) => f.drive + f.path, sort: { column: "size", descending: true }, select: "many", empty: "excluded:unsaved.none", open: show, actions: [open], copy: { path: (f) => f.path },
    columns: [
      { id: "path", title: "excluded:unsaved.file", card: "title", grows: true, min: 18, max: 200, cell: { kind: "path", value: (f) => f.path, files: true } },
      { id: "computer", title: "excluded:unsaved.computer", optional: true, cell: { kind: "text", value: (f) => f.computer ?? NOTHING } },
      { id: "size", title: "excluded:then.columns.size", card: "value", min: 5.5, cell: { kind: "size", value: (f) => f.bytes } },
      { id: "modified", title: "excluded:columns.modified", card: "note", cell: { kind: "time", value: (f) => f.changed || NOTHING } },
    ],
  };
}

function Flat({ repo, onSelect }: { repo: string; onSelect: (files: File[]) => void }) {
  const { t } = useTranslation("excluded");
  const close = useClosePanel();
  const may = usePermissions(repo);
  const { data, error, isPending } = useQuery(filesQuery(repo, null, false));
  const spec = useMemo(() => fileTable(repo, close), [repo, close]);
  if (error) return <Callout danger role="alert">{error.message}</Callout>;
  return (
    <>
      {data && data.count > data.files.length && <Note>{t("missing.biggest", { shown: format.count(data.files.length) })}</Note>}
      <Table spec={spec} rows={data?.files ?? []} may={may} waiting={isPending} onSelect={onSelect} />
    </>
  );
}

/** What is picked, whichever way: whole folders, and files of others. */
interface Chosen { whole: Group[]; files: File[]; folders: Group[]; count: number; bytes: number }

function useChosen(groups: readonly Group[], picked: Picked, flat: readonly File[], aside: boolean): Chosen {
  const files = [...flat, ...[...picked.values()].flatMap((p) => (p === "all" ? [] : [...p.values()]))];
  const whole = groups.filter((g) => picked.get(keyOf(g)) === "all");
  const of = (g: Group) => (aside ? g.aside : [g.files, g.bytes] as const);
  const keys = new Set([...whole, ...files].map(keyOf));
  return {
    whole, files, folders: groups.filter((g) => keys.has(keyOf(g))),
    count: files.length + whole.reduce((n, g) => n + of(g)[0], 0), bytes: files.reduce((n, f) => n + f.bytes, 0) + whole.reduce((n, g) => n + of(g)[1], 0),
  };
}

function Buttons({ repo, chosen, aside, onDone }: { repo: string; chosen: Chosen; aside: boolean; onDone: () => void }) {
  const { t } = useTranslation(["excluded", "files"]);
  const close = useClosePanel();
  const { data: engines } = useQuery(engineQuery);
  const [busy, setBusy] = useState(false);
  const { whole, files, folders, count } = chosen;
  const repos = [...new Set(folders.map((g) => g.repo))];
  const [one = repo] = repos;
  const room = useRoom(one);
  const cantWrite = useWhyOffIn(repos, "non_destructive");
  const isElsewhere = folders.some((g) => g.computer !== null) ? t("excluded:missing.off.computer") : null;
  const nothing = count ? null : t("excluded:missing.off.pick");
  const offRule = nothing ?? isElsewhere ?? cantWrite ?? (whole.length ? t("excluded:missing.off.whole") : files.length > MOST_RULES ? t("excluded:missing.off.many", { most: MOST_RULES }) : repos.length > 1 ? t("excluded:missing.off.repos") : null);
  const offBackUp = nothing ?? isElsewhere ?? cantWrite;

  const show = () => {
    const [file] = files, [folder] = whole;
    const path = file ? parentOf(file.path) ?? file.path : folder?.path;
    const of = file ?? folder;
    if (path && of) { close(); openLocation(repo, path, of.computer ? of.drive : ""); }
  };
  const put = async () => {
    setBusy(true);
    const items = [...whole.map((g) => ({ drive: g.drive, repo: g.repo, source: g.source, paths: [] as string[] })),
      ...folders.filter((g) => !whole.includes(g)).map((g) => ({ drive: g.drive, repo: g.repo, source: g.source, paths: files.filter((f) => keyOf(f) === keyOf(g)).map((f) => f.path) }))];
    try {
      const { files: n } = await api.post("/api/drives/missing/aside", { aside: !aside, items });
      await reloadExcluded();
      notify(t(aside ? "excluded:missing.isBack" : "excluded:missing.isAside", { count: n, shown: format.count(n) }));
      onDone();
    } catch (error) { notifyFailure(error); }
    setBusy(false);
  };
  const leaveOut = () => showExclude(one, files.map((f) => ({ path: inBackup(f, folders.find((g) => keyOf(g) === keyOf(f))), folder: false, source: f.source })));
  const backUp = async () => {
    const all = folders.reduce<Sum>(([n, size], g) => [n + g.files + g.aside[0], size + g.bytes + g.aside[1]], [0, 0]);
    const yes = await ask({
      title: t("excluded:missing.ask", { count: folders.length }),
      facts: [[t("excluded:missing.folder"), folders.map((g) => g.path).join(", ")], [t("excluded:missing.takes"), `${t("files:count", { count: all[0], shown: format.count(all[0]) })} · ${format.size(all[1])}`],
        ...(repos.length === 1 && room !== null ? [[t("excluded:backUp.free"), format.size(room)] as const] : [])],
      note: t("excluded:missing.askNote"), confirm: t("excluded:backUp.start"),
      ...(repos.length === 1 && room !== null && all[1] > room && { callout: t("excluded:backUp.tight") }),
    });
    if (!yes) return;
    for (const g of folders) {
      const byServer = runsHere(engines?.repos.find((r) => r.repo === g.repo));
      await startJob("snapshot_create", g.repo, byServer ? { source: g.source, via_server: true } : { source: g.source, description: "" }, folderOf(g.source), { quiet: folders.length > 1 });
    }
    close();
  };
  const button = (id: string, label: string, off: string | null, run: () => void, look?: "primary"): ReactNode =>
    <Button key={id} data-testid={`missing-${id}`} {...(look && { look })} disabled={busy || off !== null} title={off ?? undefined} onClick={run}>{label}</Button>;
  return (
    <>
      {button("show", t("excluded:unsaved.show"), nothing ?? (files.length + whole.length > 1 ? t("excluded:missing.off.one") : null), show)}
      {aside ? button("back", t("excluded:missing.bringBack"), nothing, () => void put(), "primary") : (
        <>
          {button("leave-out", t("excluded:missing.leaveOut"), offRule, leaveOut)}
          {button("aside", t("excluded:missing.fine"), nothing, () => void put())}
          {button("back-up", t("excluded:missing.backUp"), offBackUp, () => void backUp(), "primary")}
        </>
      )}
    </>
  );
}

/** The files that the last backups should have and lack: which folder's backup it is, why, and what can be done. */
export function Missing({ repo, onClose }: { repo: string; onClose: () => void }) {
  const { t } = useTranslation(["excluded", "files"]);
  const [by, setBy] = useState<"folder" | "file">("folder");
  const [aside, setAside] = useState(false);
  const [picked, setPicked] = useState<Picked>(NONE);
  const [flat, setFlat] = useState<readonly File[]>([]);
  const { data, error } = useQuery(groupsQuery(repo));
  const all = data?.groups ?? [];
  const groups = all.filter((g) => (aside ? g.aside[0] : g.files) > 0).toSorted((a, b) => (aside ? b.aside[1] - a.aside[1] : 0));
  const clear = () => { setPicked(NONE); setFlat([]); };
  const chosen = useChosen(groups, by === "folder" ? picked : NONE, by === "file" ? flat : [], aside);
  const [files, bytes] = all.reduce<Sum>(([n, size], g) => [n + g.files, size + g.bytes], [0, 0]);
  const put = all.reduce((n, g) => n + g.aside[0], 0);
  const amount = (n: number, size: number) => `${t("files:count", { count: n, shown: format.count(n) })} · ${format.size(size)}`;
  const onPick = (key: string, to: "all" | ReadonlyMap<string, File>) => setPicked((now) => { const next = new Map(now); if (to === "all" || to.size) next.set(key, to); else next.delete(key); return next; });
  const view = (next: () => void) => { clear(); next(); };
  return (
    <Panel id="unsaved" size="page" title={t(aside ? "excluded:missing.asideTitle" : "excluded:unsaved.title.missing")} docs="excluded" onClose={onClose}
      subtitle={data && (aside ? t("excluded:missing.asideAbout") : `${amount(files, bytes)} · ${t("excluded:missing.about")}`)}
      tools={!aside && <Segments label={t("excluded:missing.view")} data-testid="missing-view" value={by} choices={(["folder", "file"] as const).map((id) => ({ id, label: t(`excluded:missing.by.${id}`) }))} onChoose={(id) => view(() => setBy(id))} />}
      footer={{
        start: <span className="text-xs" aria-live="polite">{chosen.count ? <><b className="font-medium">{t("excluded:missing.picked", { count: chosen.count, shown: format.count(chosen.count) })}</b><span className="text-muted"> · {format.size(chosen.bytes)}</span></> : ""}</span>,
        end: <Buttons repo={repo} chosen={chosen} aside={aside} onDone={clear} />,
      }}>
      <div className={cn("flex flex-col gap-2 p-4", by === "file" && !aside ? "h-[min(34rem,68vh)] phone:h-[calc(100dvh-12rem)]" : "max-h-[68vh] phone:max-h-none")}>
        {error && <Callout danger role="alert">{error.message}</Callout>}
        {!data && !error && <Note aria-live="polite" className="py-6 text-center">{t("excluded:missing.reading")}</Note>}
        {data && (by === "file" && !aside ? <Flat repo={repo} onSelect={setFlat} /> : <Folders repo={repo} groups={groups} aside={aside} picked={picked} onPick={onPick} />)}
        {data && (aside || put > 0) && (
          <button type="button" data-testid="missing-aside-view" className="tap self-start text-xs text-muted underline underline-offset-2 hover:text-fg" onClick={() => view(() => setAside(!aside))}>
            {aside ? t("excluded:missing.toMissing") : t("excluded:missing.asideCount", { count: put, shown: format.count(put) })}
          </button>
        )}
      </div>
    </Panel>
  );
}
