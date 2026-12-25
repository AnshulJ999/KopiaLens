import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { downloadItem } from "@/actions/fetchFile";
import { hostQuery } from "@/data/host";
import { folderOf, ownerOf } from "@/data/owners";
import { useWhyOff } from "@/data/permissions";
import { aboutOf } from "@/format/exportName";
import * as format from "@/format/format";
import { nameOf } from "@/format/paths";
import { startJob } from "@/panels/job/job";
import { FullListButton, showFullList } from "@/panels/list/FullList";
import type { Fact } from "@/panels/remove/parts";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask as question } from "@/ui/confirm/confirm";
import { notifyFailure } from "@/ui/notice";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Card, Cards, List, ListRow, Section } from "@/ui/panel/parts";
import { Callout, Check, Input, LateInput, Named, Note, Segments } from "@/ui/parts";
import { pickFolder } from "@/ui/pickFolder";
import type { TableSpec } from "@/ui/table/columns";
import { type Holder, type Options, planQuery, type Preset, type RestoreItem, type RestorePlan, wholePlan } from "./data";
import { type Restoring, useRestore } from "./useRestore";

const SMALL = "h-5.5";
const isFolder = (plan: RestorePlan | undefined) => !!plan?.items.some((i) => i.type === "d");

/** What the user should know before it writes; empty when nothing on disk is at risk. */
function useWarning() {
  const { t } = useTranslation("restore");
  const atDestination = (r: Restoring, { totals }: RestorePlan): string => {
    if (r.options.delete_extra && totals.extra_unchecked) return t("warn.unchecked");
    if (r.options.delete_extra && totals.extra) return t("warn.extra", { count: totals.extra, shown: format.count(totals.extra) });
    if (r.options.overwrite_files && totals.different) return t("warn.replaced", { count: totals.different, shown: format.count(totals.different) });
    return r.mode === "original" ? t("warn.original") : "";
  };
  return (r: Restoring, plan: RestorePlan): string => {
    const missing = plan.totals.unreadable ?? 0;
    const inBackup = missing ? t(r.options.ignore_errors ? "warn.unreadable" : "warn.unreadableStops", { count: missing, shown: format.count(missing) }) : "";
    return [inBackup, atDestination(r, plan)].filter(Boolean).join(" ");
  };
}

function useFacts() {
  const { t } = useTranslation(["restore", "files"]);
  return (r: Restoring, plan: RestorePlan): Fact[] => {
    const { items, totals } = plan;
    const [one] = items;
    const expired = items.filter((i) => i.expired).length;
    const single = items.length === 1 && one;
    return [
      [t("facts.restore"), single ? one.full_path : t("items", { count: items.length })],
      ...(single && one.snap_time ? [[t("facts.snapshot"), format.moment(one.snap_time)] as const] : []),
      [t("facts.to"), single ? one.target : r.mode === "folder" ? r.ask.target : t(r.mode === "original" ? "facts.origins" : "facts.besides")],
      [t("facts.files"), `${format.count(totals.files)} · ${format.size(totals.size)}`],
      ...(expired ? [[t("facts.modified"), single ? t("facts.expired") : t("facts.expiredSome", { count: expired })] as const] : []),
      [t("facts.existing"), t(`facts.existingAs.${r.preset}`)],
      [t("facts.onDisk"), t(totals.capped && !plan.full_check ? "facts.onDiskCapped" : "facts.onDiskNow", { new: format.count(totals.new), same: format.count(totals.identical), different: format.count(totals.different) })],
      ...(r.options.delete_extra ? [[t("facts.deleted"), totals.extra_unchecked ? t("facts.notChecked") : t("facts.notInSnapshot", { count: totals.extra, shown: format.count(totals.extra) })] as const] : []),
    ];
  };
}

function Buttons({ r, label }: { r: Restoring; label: string }) {
  const { t } = useTranslation(["restore", "files"]);
  const client = useQueryClient();
  const close = useClosePanel();
  const off = useWhyOff(r.repo, "restores");
  const warning = useWarning();
  const factsOf = useFacts();
  const [busy, setBusy] = useState(false);
  const danger = r.mode === "original" || r.options.delete_extra || (r.isPreview && r.options.overwrite_files && !!r.plan?.totals.different);
  const go = async () => {
    // Nothing is written before it was compared with what is there.
    let plan = r.isPreview ? r.plan : undefined;
    setBusy(true);
    try {
      plan ??= await client.fetchQuery(planQuery(r.ask, true));
    } catch (error) {
      notifyFailure(error);
    } finally {
      setBusy(false);
    }
    if (!plan) return;
    r.preview();
    const callout = warning(r, plan);
    const yes = await question({ title: t("ask", { what: label }), facts: factsOf(r, plan), ...(callout && { callout }), confirm: t("go"), danger });
    if (!yes) return;
    const to = r.mode === "folder" ? r.ask.target : plan.items[0]?.target ?? "";
    setBusy(true);
    const id = await startJob("restore", r.repo, { items: plan.items.map((i) => ({ source_id: i.source_id, target: i.target })), options: r.options, label_target: to }, t("jobLabel", { what: label, target: to }));
    setBusy(false);
    if (id) close();
  };
  const [one] = r.items;
  return (
    <>
      {off && <Note className="text-warn">{off}</Note>}
      {r.items.length === 1 && one && r.plan && <Button look="quiet" onClick={() => void downloadItem({ repo: r.repo, path: one.full_path, folder: isFolder(r.plan), source: one.source, snapshot: one.snapshot_id ?? null }, one.version ? { content: one.content_id } : undefined)}>{t(isFolder(r.plan) ? "downloadZip" : "files:download.name")}</Button>}
      <Button data-testid="restore-preview" title={r.hasTarget ? undefined : t("pickFirst")} disabled={!r.hasTarget || r.loading || !r.items.length} onClick={r.preview}>{t("preview")}</Button>
      <Button look={danger ? "danger" : "primary"} data-testid="restore-go" title={r.hasTarget ? undefined : t("pickFirst")} disabled={!r.hasTarget || r.loading || busy || !r.items.length || off !== null} onClick={() => void go()}>{t("go")}…</Button>
    </>
  );
}

/** Which backup to take it from, where several have it. */
function From({ r }: { r: Restoring }) {
  const { t } = useTranslation("restore");
  const labelOf = (h: Holder, all: readonly Holder[]) => [
    new Set(all.map((x) => ownerOf(x.source))).size > 1 ? h.source : folderOf(h.source), h.snapshots && t("snapshots", { count: h.snapshots }), h.latest && t("newest", { when: format.time(h.latest, true).shown }),
  ].filter(Boolean).join(" · ");
  if (!r.choices.length) return null;
  return (
    <Named label={t("from.label")}>
      {r.choices.map(({ path, holders, source }) => (
        <label key={path} className="mb-1 flex items-center gap-2 text-xs">
          {r.wanted.length > 1 && <span translate="no" className="min-w-0 flex-1 truncate font-mono">{path}</span>}
          <select value={source} onChange={(e) => r.choose(path, e.target.value)} aria-label={t("from.label")} className="h-(--ctl-h) max-w-full rounded-md border border-bd bg-surface2 px-2 phone:h-10">
            {holders.map((h) => <option key={h.source} value={h.source}>{labelOf(h, holders)}</option>)}
          </select>
        </label>
      ))}
      <Note>{t("from.note")}</Note>
    </Named>
  );
}

function Where({ r }: { r: Restoring }) {
  const { t } = useTranslation(["restore", "folders"]);
  const { data: windows } = useQuery({ ...hostQuery, select: (h) => h.os === "windows" });
  const [one] = r.plan?.items ?? [];
  return (
    <Named label={t("to.label")}>
      <Segments label={t("to.label")} data-testid="restore-to" value={r.mode} onChoose={r.setMode} choices={[
        { id: "folder", label: t("to.folder") }, { id: "original", label: t("to.original"), tip: t("to.originalTip") },
        ...(isFolder(r.plan) ? [] : [{ id: "beside" as const, label: t("to.beside"), tip: t("to.besideTip") }]),
      ]} />
      {r.mode === "folder" && (
        <div className="mt-2 flex items-center gap-2">
          <LateInput value={r.target} onCommit={r.setTarget} wait={400} aria-label={t("to.folder")} data-testid="restore-target" placeholder={t(windows ? "to.hintWindows" : "to.hint")} spellCheck={false} className="font-mono" />
          <Button className="h-[2.125rem] phone:h-10" title={t("to.browseTip")} onClick={() => void pickFolder(r.target).then((chosen) => { if (chosen) r.setTarget(chosen); })}>{t("folders:browse")}</Button>
        </div>
      )}
      {r.mode === "folder" && r.items.length > 1 && <Note className="mt-1">{t("to.flat")}</Note>}
      {r.mode !== "folder" && r.items.length === 1 && one?.target && <Note className="mt-1 break-all">{t("to.writes", { target: one.target })}</Note>}
    </Named>
  );
}

type Switch = { [K in keyof Options]: Options[K] extends boolean ? K : never }[keyof Options];
const PLAIN: Switch[] = ["restore_owners", "restore_permissions", "restore_times", "skip_existing", "ignore_errors", "write_files_atomically", "write_sparse_files", "ignore_permission_errors"];
const CAREFUL: Switch[] = ["overwrite_files", "overwrite_directories", "overwrite_symlinks"];

function MoreOptions({ r }: { r: Restoring }) {
  const { t } = useTranslation("restore");
  const { options, patch } = r;
  const [open, setOpen] = useState(false);
  const box = (id: Switch, className?: string) => <Check key={id} checked={options[id]} onChange={(e) => patch({ [id]: e.target.checked })} className={className ?? ""}>{t(`option.${id}`)}</Check>;
  const number = (id: "parallel" | "shallow" | "shallow_minsize_kb", hint?: string) => (
    <Input type="number" min={id === "parallel" ? 1 : 0} value={options[id]} placeholder={hint} aria-label={t(`option.${id}`)} className="h-7 w-20 text-xs"
      onChange={(e) => patch(id === "parallel" ? { parallel: Math.max(1, Number(e.target.value) || 1) } : { [id]: e.target.value })} />
  );
  return (
    <details open={open || r.preset === "custom"} onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary className="cursor-pointer text-(length:--fs-sm) font-semibold select-none">{t("more")} <span className="font-normal text-faint">{t("moreAre")}</span></summary>
      <div className="mt-2 grid grid-cols-2 gap-x-4 gap-y-1 @lg:grid-cols-3">{PLAIN.map((id) => box(id))}{CAREFUL.map((id) => box(id, "text-warn"))}{box("delete_extra", "text-danger")}</div>
      <div className="mt-2 flex flex-wrap items-center gap-3 text-xs">
        <span className="flex items-center gap-1">{t("option.parallel")} {number("parallel")}</span>
        <span className="flex items-center gap-1" title={t("option.shallowTip")}>{t("option.shallow")} {number("shallow", t("option.full"))}</span>
        {options.shallow !== "" && <span className="flex items-center gap-1" title={t("option.minsizeTip")}>{t("option.shallow_minsize_kb")} {number("shallow_minsize_kb", "0")} KB</span>}
        {/\.zip$/i.test(r.target) && box("zip_uncompressed")}
      </div>
    </details>
  );
}

const LISTS = { unreadable: ["unreadable_paths", "unreadable"], different: ["different_paths", "different"], bad: ["bad_paths", "bad_names"], extra: ["extra_paths", "extra"] } as const;
type ListName = keyof typeof LISTS;
const pathsIn = (plan: RestorePlan, list: ListName) => plan.items.flatMap((i) => i[LISTS[list][0]] ?? []);
const pathsTable: TableSpec<{ path: string }> = {
  id: "list-paths", rowId: (r) => r.path, sort: { column: "path", descending: false }, select: "one", empty: "table:nothing", actions: [],
  columns: [{ id: "path", title: "restore:path", grows: true, min: 20, max: 100, card: "title", cell: { kind: "path", files: true, value: (r) => r.path } }],
};

function Paths({ r, plan, list, title, note }: { r: Restoring; plan: RestorePlan; list: ListName; title: string; note?: string }) {
  const { t } = useTranslation("restore");
  const paths = pathsIn(plan, list);
  const total = plan.totals[LISTS[list][1]] ?? 0;
  if (!paths.length) return null;
  const all = () => showFullList({
    title, spec: pathsTable, name: `restore-${list}`, about: aboutOf(r.items.map((i) => i.full_path)),
    load: async () => pathsIn(total > paths.length ? await wholePlan(r.ask) : plan, list).map((path) => ({ path })),
  });
  return (
    <Section title={title} count={total > paths.length ? t("firstListed", { shown: format.count(paths.length) }) : undefined} actions={<FullListButton shown={paths.length} total={total} onClick={all} />}>
      {note && <Note>{note}</Note>}
      <List className="max-h-38">{paths.map((path) => <ListRow key={path}><span translate="no" className="font-mono break-all">{path}</span></ListRow>)}</List>
    </Section>
  );
}

/** What a restore would change on disk. */
function Preview({ r, plan }: { r: Restoring; plan: RestorePlan }) {
  const { t } = useTranslation(["restore", "files"]);
  const { totals } = plan;
  const { overwrite_files: replaces, delete_extra: deletes, ignore_errors: goesOn } = r.options;
  const missing = totals.unreadable ?? 0;
  return (
    <div className={cn("space-y-3", r.loading && "kl-waiting")} data-testid="restore-result">
      <Cards five={deletes}>
        <Card field="files" name={t("cards.files")} value={format.count(totals.files)} />
        <Card field="new" look="ok" name={t("cards.new")} value={format.count(totals.new)} />
        <Card field="identical" name={t("cards.identical")} tip={t("cards.identicalTip")} value={format.count(totals.identical)} />
        <Card field="different" look={totals.different ? "warn" : "plain"} name={t(replaces ? "cards.replaced" : "cards.kept")} value={format.count(totals.different)} />
        {deletes && <Card field="deleted" look={totals.extra || totals.extra_unchecked ? "warn" : "plain"} name={t("cards.deleted")} value={totals.extra_unchecked ? t("facts.notChecked") : format.count(totals.extra)} />}
      </Cards>
      {plan.items.some((i) => i.archive) && <Note>{t("archive")}</Note>}
      {totals.capped && !plan.full_check && (
        <div className="flex flex-wrap items-center gap-2">
          <Note>{t("capped")}</Note>
          {r.check.running ? <><Note aria-live="polite">{t("checkingAll", { count: r.check.listed, shown: format.count(r.check.listed) })}</Note><Button look="quiet" className={SMALL} onClick={r.stopChecking}>{t("stop")}</Button></>
            : <Button look="quiet" className={SMALL} onClick={r.checkAll}>{t("checkAll")}</Button>}
          {r.check.error && <span className="text-xs text-danger">{r.check.error}</span>}
        </div>
      )}
      <Paths r={r} plan={plan} list="unreadable" title={t("unreadable", { count: missing, shown: format.count(missing) })} note={t(goesOn ? "restIsRestored" : "stopsThere")} />
      <Paths r={r} plan={plan} list="different" title={t(replaces ? "cards.replaced" : "differentKept")} />
      <Paths r={r} plan={plan} list="bad" title={t("badNames", { count: totals.bad_names })} note={t(goesOn ? "restIsRestored" : "badNamesNote")} />
      {deletes && <Paths r={r} plan={plan} list="extra" title={t("deletedThere")} />}
    </div>
  );
}

function Restore({ repo, items, label, onClose }: { repo: string; items: readonly RestoreItem[]; label: string; onClose: () => void }) {
  const { t } = useTranslation(["restore", "files"]);
  const r = useRestore(repo, items);
  const [one] = r.plan?.items ?? [];
  const single = r.items.length === 1 && one;
  const presets: { id: Preset; label: string; tip: string; off?: boolean }[] = [
    { id: "safe", label: t("existing.safe"), tip: t("existing.safeTip") }, { id: "replace", label: t("existing.replace"), tip: t("existing.replaceTip") }, { id: "exact", label: t("existing.exact"), tip: t("existing.exactTip") },
    { id: "custom", label: t("existing.custom"), tip: t("existing.customTip"), off: r.preset !== "custom" },
  ];
  return (
    <Panel id="restore" size="large" title={<span className="truncate">{t("title", { what: label })}</span>} help={t("help")} docs="restore" onClose={onClose}
      subtitle={single && <><span translate="no" className="font-mono">{one.full_path}</span>{[one.type === "d" && t("files:count", { count: one.files, shown: format.count(one.files) }), format.size(one.size), one.snap_time && t("ofSnapshot", { when: format.moment(one.snap_time) })].filter(Boolean).map((x) => ` · ${x}`)}</>}
      footer={{ start: <Note className="phone:hidden">{t("noDryRun")}</Note>, end: <Buttons r={r} label={label} /> }}>
      <div className="space-y-4 p-4">
        <From r={r} />
        {r.wanted.length > 1 && (
          <List className="max-h-28">
            {r.items.map((i, at) => <ListRow key={`${i.source}|${i.full_path}`}><span translate="no" className="min-w-0 flex-1 font-mono break-all">{i.full_path}</span><span className="shrink-0 text-muted tabular-nums">{r.plan?.items[at] && format.size(r.plan.items[at].size)}</span></ListRow>)}
          </List>
        )}
        <Where r={r} />
        <Named label={t("existing.label")}>
          <Segments label={t("existing.label")} data-testid="restore-existing" value={r.preset} choices={presets} onChoose={(id) => { if (id !== "custom") r.setPreset(id); }} />
        </Named>
        <MoreOptions r={r} />
        {r.isMissing && <Callout>{t("missing")}</Callout>}
        {r.error && <Callout role="alert">{r.error}</Callout>}
        {r.loading && !r.isPreview && <Note aria-live="polite">{t("checking")}</Note>}
        {r.isPreview && r.plan && !r.error && <Preview r={r} plan={r.plan} />}
      </div>
    </Panel>
  );
}

/** Restores files and folders to a folder, or to where they came from. */
export function showRestore(repo: string, items: readonly RestoreItem[], label: string = items.length === 1 ? nameOf(items[0]?.full_path ?? "") : ""): void {
  showPanel((close) => <Labelled repo={repo} items={items} label={label} onClose={close} />);
}
function Labelled(props: { repo: string; items: readonly RestoreItem[]; label: string; onClose: () => void }) {
  const { t } = useTranslation("restore");
  return <Restore {...props} label={props.label || t("items", { count: props.items.length })} />;
}
