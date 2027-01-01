import { CaretDown } from "@phosphor-icons/react";
import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useKopiaRepo } from "@/data/app";
import { allDrives, drivesStateQuery } from "@/data/drives";
import { usePermissions, useWhyOff } from "@/data/permissions";
import { useRepoLabel } from "@/data/repoNames";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { showBackUpOf } from "@/panels/excluded/backUpOf";
import { dayEntries, dayName, daysQuery } from "@/screens/excluded/days";
import { Breadcrumbs } from "@/ui/Breadcrumbs";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { Help } from "@/ui/Help";
import { Loading } from "@/ui/Loading";
import { DropMenu } from "@/ui/menu/DropMenu";
import { Callout, Note } from "@/ui/parts";
import { Pill } from "@/ui/panel/parts";
import { ProMark, proAllows } from "@/ui/pro";
import { Table } from "@/ui/table/Table";
import { ViewError } from "@/ui/ViewError";
import { driveName, isBusy, lostQuery, needsOf, openTool, pathOn, percentOf, previewQuery, recoveriesQuery, type ToolsView, withList } from "../data";
import { Figure, ToolHead } from "../parts";
import { showLostFiles, showOrder } from "./Lists";
import { PlanPage } from "./PlanPage";
import { showStart } from "./StartPlan";
import { type Entry, lostTable } from "./table";

export type Change = (part: Partial<ToolsView>, step?: boolean) => void;

function Step({ at, name, children }: { at: number; name: string; children: React.ReactNode }) {
  return (
    <li className="flex break-inside-avoid gap-2.5 border-t border-bd-soft py-2.5 first:border-t-0 @2xl:@max-5xl:border-t-0">
      <span className="grid size-[1.375rem] shrink-0 place-items-center rounded-full border border-bd text-(length:--fs-xs) font-semibold">{at}</span>
      <div className="min-w-0 text-xs"><p className="font-medium">{name}</p><div className="mt-0.5 wrap-anywhere text-muted">{children}</div></div>
    </li>
  );
}

const LINK = "tap underline underline-offset-2 hover:text-fg";
/** Bytes a restore brings besides what is needed, from which on the plan says so. */
const WORTH_SAYING = 1e9;

/** What each step of the plan would be, in figures. */
function Steps({ repo, drive, path, day }: { repo: string; drive: string; path: string; day: number }) {
  const { t } = useTranslation(["tools", "files"]);
  const label = useRepoLabel();
  const part = { drive, day, folder: "" };
  const { data, error } = useTabQuery(previewQuery(repo, part));
  const files = (n: number) => t("files:count", { count: n, shown: format.count(n) });
  const hasKopia = useKopiaRepo(repo) !== null;
  if (error && !data) return <Callout danger role="alert">{error.message}</Callout>;
  if (!data) return <Note aria-live="polite" className="py-3">{t("tools:recovery.working")}</Note>;
  const { sums, repos, outdated, older, left, brings, without, order_count: orders } = data;
  const theirs = sums.backblaze[1] + sums.newer[1];
  const extra = brings[1] - sums.kopia[1];
  const namesOf = (isOnIt: boolean) => without.filter((w) => (w.part === "drive") === isOnIt).map((w) => w.name ?? w.repo);
  const onIt = namesOf(true), unread = namesOf(false);
  const before = hasKopia ? 2 : 1;
  return (
    <ol data-testid="recovery-steps" className="gap-x-8 @2xl:columns-2 @5xl:columns-1">
      <Step at={1} name={t("tools:recovery.steps.drive")}>
        <p>{t("tools:recovery.steps.needs", { size: format.size(needsOf(data)) })}</p>
        {extra > WORTH_SAYING && <p className="mt-1">{t("tools:recovery.steps.extra", { size: format.size(extra) })}</p>}
        {onIt.length > 0 && <p className="mt-1 text-warn" data-testid="recovery-on-it">{t("tools:recovery.steps.onIt", { count: onIt.length, repo: onIt.join(", "), drive: driveName(path) })}</p>}
        {unread.length > 0 && <p className="mt-1 text-warn">{t("tools:recovery.steps.unread", { count: unread.length, repo: unread.join(", ") })}</p>}
      </Step>
      {hasKopia && <Step at={2} name={t("tools:recovery.steps.kopia", { size: format.size(sums.kopia[1]) })}>
        <p>{t("tools:recovery.steps.smallFirst")}</p>
        {repos.length > 1 && <ul className="mt-1">{repos.map((r) => <li key={r.repo}>{t("tools:recovery.steps.from", { repo: label(r.repo), size: format.size(r.bytes) })}</li>)}</ul>}
        {outdated[0] > 0 && <p className="mt-1">{t("tools:recovery.steps.outdated", { count: outdated[0], shown: format.count(outdated[0]) })}</p>}
        {older[0] > 0 && <p className="mt-1">{t("tools:recovery.steps.older", { files: files(older[0]), size: format.size(older[1]) })}</p>}
        {left[0] > 0 && <p className="mt-1 text-warn">{t("tools:recovery.steps.left", { files: files(left[0]), size: format.size(left[1]) })}</p>}
      </Step>}
      {orders > 0 && (
        <Step at={before + 1} name={t("tools:recovery.steps.backblaze", { size: format.size(theirs) })}>
          <button type="button" className={LINK} data-testid="show-order" onClick={() => showOrder(data.order, orders, path)}>{t("tools:recovery.steps.list")}</button>
          {sums.newer[0] > 0 && <p className="mt-1">{t("tools:recovery.steps.newer", { files: files(sums.newer[0]) })}</p>}
        </Step>
      )}
      <Step at={before + (orders ? 2 : 1)} name={t("tools:recovery.steps.check")}>{t("tools:recovery.steps.against", { drive: driveName(path) })}</Step>
      <Step at={before + (orders ? 3 : 2)} name={t("tools:recovery.steps.gone", { size: format.size(sums.nowhere[1]) })}>
        {sums.nowhere[0] ? <button type="button" className={LINK} data-testid="show-gone" onClick={() => showLostFiles(repo, part)}>{t("tools:recovery.steps.files", { files: files(sums.nowhere[0]) })}</button> : t("tools:recovery.steps.nothing")}
      </Step>
    </ol>
  );
}

/** Made anew only for another folder, or the table would lose what is selected. */
const useLostTable = (repo: string, kopia: string | null, drive: string, id: string, folder: string, isHere: boolean) => useMemo(() => lostTable({ repo, kopia, drive, id, folder, isHere }), [repo, kopia, drive, id, folder, isHere]);

/** What would happen if a drive failed: the figures, the plan, and every folder with what would be gone. Nothing is restored here. */
function Rehearsal({ repo, view, change }: { repo: string; view: ToolsView; change: Change }) {
  const { t } = useTranslation(["tools", "files", "excluded"]);
  const may = usePermissions(repo);
  // What only kopia can do, restoring and backing up, goes to a repository of it from Backblaze's view too
  const kopia = useKopiaRepo(repo);
  const off = useWhyOff(kopia ?? repo, "restores");
  const { data: state } = useTabQuery(drivesStateQuery);
  const { data: plans = [] } = useTabQuery(recoveriesQuery);
  const [picked, setPicked] = useState<Entry | null>(null);
  const drives = state ? withList(allDrives(state)) : [];
  const drive = drives.find((d) => d.id === view.drive) ?? drives[0];
  const id = drive?.id ?? "";
  const { data: days = [] } = useTabQuery({ ...daysQuery(repo, id), enabled: id !== "" });
  const { data: all, error, refetch } = useTabQuery({ ...lostQuery(repo, { drive: id, day: view.day, folder: "" }), enabled: id !== "" });
  const { data: here, isPlaceholderData, error: folderError } = useTabQuery({ ...lostQuery(repo, { drive: id, day: view.day, folder: view.folder }), enabled: id !== "" });
  const top = drive?.path ?? "";
  const other = state?.computers.find((c) => c.drives.some((d) => d.id === id));
  const otherId = other ? id : "";
  const { folder: opened } = view;
  const spec = useLostTable(repo, kopia, top, otherId, opened, !!drive?.here && !other);
  if (!state) return <Loading />;
  if (!drive) return <div className="space-y-3"><ToolHead repo={repo} title={t("tools:recovery.name")} /><Note>{t("tools:recovery.unset")}</Note></div>;
  if (error && !all) return <ViewError title={t("tools:recovery.failed")} error={error} onRetry={() => void refetch()} />;

  const name = driveName(drive.path);
  const isGone = !drive.here;
  const shown = days.find((d) => d.number === view.day);
  const names = view.folder ? view.folder.split("/") : [];
  const go = (part: Partial<ToolsView>) => { setPicked(null); change(part, true); };
  const wayOf = (e: Entry) => (view.folder ? `${view.folder}/${e.name}` : e.name);
  const forReal = () => { if (proAllows("recover", repo)) showStart({ repo, drive, day: view.day, folder: "", isTrial: false }); };
  const trial = () => showStart({ repo, drive, day: view.day, folder: picked?.is_dir ? wayOf(picked) : view.folder, isTrial: true, choices: all?.items ?? [] });
  const menu = (label: string, tip: string, entries: Parameters<typeof DropMenu>[0]["entries"], testId: string) => <DropMenu entries={entries} button={<Button title={tip} data-testid={testId}>{label}<CaretDown size={12} className="text-muted" /></Button>} />;
  const elsewhere = other ? t("tools:recovery.elsewhere", { computer: other.name }) : undefined;
  const mine = plans.filter((p) => p.drive === id);
  const files = (n: number) => t("files:count", { count: n, shown: format.count(n) });
  const inBackup = picked && picked.sums.nowhere[0] > 0;
  return (
    <div className="flex h-full flex-col gap-3 overflow-auto" data-testid="recovery">
      <ToolHead repo={repo} title={t(isGone ? "tools:recovery.isGone" : view.day ? "tools:recovery.titleThen" : "tools:recovery.title", { drive: name })} mark={!isGone && <Pill tone="accent">{t("tools:recovery.rehearsal")}</Pill>}
        about={t(isGone ? "tools:recovery.aboutGone" : "tools:recovery.aboutHere", { when: format.moment(shown?.at ?? drive.list?.fresh ?? 0) })}
        tools={<>
          {drives.length > 1 && menu(t("tools:recovery.another"), t("tools:drive"), drives.map((d) => ({ id: d.id, label: [driveName(d.path), state.computers.find((c) => c.drives.some((x) => x.id === d.id))?.name].filter(Boolean).join(" · "), checked: d.id === id, run: () => go({ drive: d.id, folder: "", day: 0 }) })), "recovery-drive")}
          {days.length > 0 && menu(view.day ? dayName(shown) : t("tools:recovery.newest"), t("tools:recovery.dayTip"), dayEntries(days, view.day, (day) => go({ day, folder: "" })), "recovery-day")}
          {kopia !== null && <Button look={isGone ? "primary" : "normal"} data-testid="recover-all" disabled={!!elsewhere || off !== null} title={elsewhere ?? off ?? undefined} onClick={forReal}>{t(isGone ? "tools:recovery.getBack" : "tools:recovery.restoreAll", { drive: name })}<ProMark feature="recover" repo={repo} /></Button>}
          {!isGone && kopia !== null && <Button look="primary" data-testid="recover-trial" disabled={!!elsewhere || off !== null} title={elsewhere ?? off ?? undefined} onClick={trial}>{t("tools:recovery.try")}</Button>}
          <Help docs="drive-recovery">{t("tools:recovery.help")}</Help>
        </>} />
      <div className="@container flex min-h-0 flex-1 shrink-0 flex-col gap-3 phone:flex-none">
        <dl className={cn("grid shrink-0 grid-cols-2 gap-3", kopia === null ? "@3xl:grid-cols-3" : "@3xl:grid-cols-4")}>
          <Figure id="all" name={t("tools:recovery.onIt")} value={all ? format.size(all.sums.all[1]) : "…"} below={all && files(all.sums.all[0])} />
          {kopia !== null && <Figure id="kopia" tone="ok" name={t("tools:recovery.fromKopia")} value={all ? format.size(all.sums.kopia[1]) : "…"} below={t("tools:recovery.byKopiaLens")} />}
          <Figure id="backblaze" name={t(kopia === null ? "tools:recovery.fromBackblaze" : "tools:recovery.onlyBackblaze")} value={all ? (all.sums.backblaze[0] ? format.size(all.sums.backblaze[1]) : "–") : "…"} below={all?.sums.backblaze[0] ? t("tools:recovery.ordered") : undefined} />
          <Figure id="nowhere" tone={all?.sums.nowhere[0] ? "danger" : undefined} name={t(isGone ? "tools:recovery.isLost" : "tools:recovery.wouldBeGone")} value={all ? (all.sums.nowhere[0] ? format.size(all.sums.nowhere[1]) : "–") : "…"} below={all?.sums.nowhere[0] ? files(all.sums.nowhere[0]) : undefined} />
        </dl>
        <div className="grid flex-1 grid-rows-[auto_minmax(0,1fr)] gap-3 @5xl:min-h-0 @5xl:grid-cols-[20rem_minmax(0,1fr)] @5xl:grid-rows-1">
          <section className="kl-card rounded-lg border border-bd bg-surface px-3.5 py-2.5 @5xl:max-h-full @5xl:self-start @5xl:overflow-auto">
            <h2 className="text-sm font-semibold">{t("tools:recovery.plan")}</h2>
            {all && <Steps key={`${id}/${view.day}`} repo={repo} drive={id} path={drive.path} day={view.day} />}
            {mine.length > 0 && (
              <div className="border-t border-bd-soft pt-2 text-xs">
                <h3 className="font-medium">{t("tools:recovery.earlier")}</h3>
                <ul>{mine.map((p) => <li key={p.id}><button type="button" data-testid="recovery-plan" className="py-0.5 text-left text-muted underline underline-offset-2 hover:text-fg touch:min-h-11" onClick={() => openTool(repo, "recovery", { plan: p.id })}>
                  {[p.is_trial ? p.way : t("tools:recovery.whole"), format.day(p.made), isBusy(p) ? `${percentOf(p)}%` : t(p.finished === null ? "tools:recovery.unfinished" : "tools:recovery.finished")].join(" · ")}</button></li>)}</ul>
              </div>
            )}
          </section>
          <div className="flex min-h-80 min-w-0 flex-col gap-2 phone:h-[70vh]">
            <Breadcrumbs crumbs={[{ id: "", label: name }, ...names.map((label, i) => ({ id: names.slice(0, i + 1).join("/"), label }))]} onOpen={(folder) => go({ folder })} />
            {folderError && !here ? <Callout danger role="alert">{folderError.message}</Callout>
              : <Table spec={spec} rows={here?.items ?? []} may={may} about={`${id}/${view.day}/${view.folder}`} waiting={!here || isPlaceholderData} onSelect={(rows) => setPicked(rows[0] ?? null)} />}
            {!isGone && !other && kopia !== null && (
              <div className="flex shrink-0 items-center gap-3 text-xs text-muted phone:hidden">
                <span className="min-w-0 flex-1 truncate">{picked ? <span translate="no">{pathOn(drive.path, wayOf(picked))}</span> : t("tools:recovery.select")}</span>
                <Button data-testid="recovery-back-up" disabled={!inBackup} title={inBackup ? undefined : t(picked ? "tools:recovery.isSafe" : "tools:recovery.select")} onClick={() => { if (picked) void showBackUpOf(kopia, pathOn(drive.path, view.folder), picked.name); }}>{t("tools:recovery.backUp")}</Button>
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

/** Drive recovery: a plan that was started, or what it would be. */
export function Recovery({ repo, view, change }: { repo: string; view: ToolsView; change: Change }) {
  return view.plan ? <PlanPage key={view.plan} repo={repo} id={view.plan} /> : <Rehearsal repo={repo} view={view} change={change} />;
}
