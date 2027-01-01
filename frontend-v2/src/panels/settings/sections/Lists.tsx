import { useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import { hoursOf, pauseChoices } from "@/actions/backups";
import { useOpenPlace } from "@/address/place";
import { openTab } from "@/address/view";
import { api } from "@/api/client";
import { appUrl } from "@/boot";
import { appQuery, repoKind, useKopiaRepo } from "@/data/app";
import { allDrives, drivesStateQuery } from "@/data/drives";
import { helpQuery } from "@/data/help";
import { hostQuery } from "@/data/host";
import { indexStatusQuery, startAllIndexes } from "@/data/indexStatus";
import { addBackblaze, foundBackblazeQuery } from "@/data/repoAdmin";
import { useRepoLabel } from "@/data/repoNames";
import * as format from "@/format/format";
import { JoinRow } from "@/panels/excluded/Join";
import { useUpdateCheck } from "@/panels/help/Update";
import { say } from "@/text/text";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { notify, notifyFailure, notifyWarning } from "@/ui/notice";
import { useClosePanel } from "@/ui/panel/Panel";
import { Callout, Note } from "@/ui/parts";
import { DayTime, Pick, SavedInput, SetButton } from "../controls";
import { aboutQuery, autostartQuery, copyIndexNow, diskLookupQuery, indexCopiesQuery, pauseIndexing, pauseQuery, resumeIndexing, setAutostart, usagePreviewQuery } from "../data";
import { fieldOf, type Key } from "../fields";
import { useNames } from "../names";
import { Between, Group, Row, Setting } from "../Row";
import { showTakeOver } from "../TakeOver";
import { saveSetting, storeSetting, useSaved, useValue } from "../values";
import { DiskPlaces } from "./DiskPlaces";
import { NeedsKopia } from "./NeedsKopia";

const Rows = ({ names }: { names: readonly Key[] }) => names.map((name) => <Row key={name} name={name} />);
const Intro = ({ children }: { children: React.ReactNode }) => <Between><Note>{children}</Note></Between>;

export function Desktop() {
  const { t } = useTranslation("settings");
  const { data: autostart } = useQuery(autostartQuery);
  const { data: about } = useQuery(aboutQuery);
  const { value: icon } = useValue("tray_icon");
  const { choiceOf } = useNames();
  const change = useMutation({
    mutationFn: setAutostart,
    onError: notifyFailure,
    onSuccess: (how) => { if (how !== "done") notifyWarning(t(how === "silent" ? "autostart.silent" : "autostart.refused")); },
  });
  const icons = fieldOf("tray_icon");
  return (
    <>
      <Intro>{t("intro.desktop")}</Intro>
      {autostart?.available && (
        <Row name="autostart"><SetButton aria-pressed={autostart.on} disabled={change.isPending} data-testid="set-autostart" onClick={() => change.mutate(!autostart.on)}>{t(change.isPending ? "autostart.changing" : autostart.on ? "on" : "off")}</SetButton></Row>
      )}
      <Row name="desktop_signin" />
      {about?.platform !== "linux" && (
        <>
          <Row name="tray_click"><Setting name="tray_click" className="w-44" /></Row>
          <Row name="tray_double_click"><Setting name="tray_double_click" className="w-44" /></Row>
          <Row name="tray_icon" stacked>
            <div className="flex flex-wrap gap-1.5">
              {icons.kind === "pick" && icons.of.map((id) => (
                <Pick key={id} on={icon === id} className="h-9" onClick={() => void saveSetting("tray_icon", id)}>
                  <span className="grid size-6 place-items-center rounded bg-[#202024]"><img src={appUrl(`/static/logos/tray/${id}.png`)} alt="" className="size-5" /></span>{choiceOf("tray_icon", id)}
                </Pick>
              ))}
            </div>
          </Row>
        </>
      )}
      <Row name="notifications"><Setting name="notifications" className="w-44" /></Row>
    </>
  );
}

function Pause() {
  const { t } = useTranslation("settings");
  const { data: pause } = useQuery(pauseQuery);
  const start = async (choice: string) => {
    const hours = await hoursOf(choice, t("pause.title"));
    if (hours !== null) await pauseIndexing(hours).catch(notifyFailure);
  };
  if (pause?.paused) {
    return (
      <span className="flex items-center gap-2"><span className="text-xs text-warn">{pause.until ? t("pause.until", { when: format.moment(pause.until) }) : t("pause.open")}</span>
        <SetButton onClick={() => void resumeIndexing().then(() => notify(t("pause.resumed")), notifyFailure)}>{t("pause.resume")}</SetButton></span>
    );
  }
  return <span className="flex flex-wrap justify-end gap-1 phone:justify-start">{pauseChoices.map(({ id, label }) => <Button key={id} onClick={() => void start(id)}>{say(label)}</Button>)}</span>;
}

function IndexAll() {
  const { t } = useTranslation(["settings", "shell"]);
  const start = useMutation({ mutationFn: startAllIndexes, onSuccess: (count) => notify(t("shell:status.allStarted", { count })), onError: notifyFailure });
  return <SetButton data-testid="set-index-all" disabled={start.isPending} onClick={() => start.mutate()}>{t("settings:indexAll")}</SetButton>;
}

function FullRebuild() {
  const { t } = useTranslation("settings");
  const { repo = "" } = useOpenPlace();
  const { data: opened } = useQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo) });
  const works = !!opened && repoKind(opened) === "kopia";
  const { data: status } = useQuery({ ...indexStatusQuery(repo), enabled: works });
  const label = useRepoLabel();
  const start = useMutation({
    mutationFn: async () => {
      const answer = await api.post("/api/index/build", undefined, { query: { repo, full: true } }) as { started?: boolean; reason?: string };
      if (answer.started === false) throw new Error(answer.reason || t("rebuild.failed"));
    },
    onSuccess: () => notify(t("rebuild.started", { repo: label(repo) })),
    onError: notifyFailure,
  });
  return <SetButton disabled={!works || !!status?.building || start.isPending} title={works ? t("rebuild.tip", { repo: label(repo) }) : t("rebuild.pick")} onClick={() => start.mutate()}>{t("rebuild.button")}</SetButton>;
}

/** How the last copy of one thing went. */
interface Copied { ok?: boolean; at?: number; bytes?: number; error?: string; connections?: number | null; without_password?: number; by_key?: number }

function IndexCopies() {
  const { t } = useTranslation("settings");
  const label = useRepoLabel();
  const { value: folder } = useValue("index_backup_dir");
  const { data } = useQuery(indexCopiesQuery);
  const copy = useMutation({ mutationFn: copyIndexNow, onSuccess: () => notify(t("copies.started")), onError: (e) => notifyWarning(t("copies.failed", { reason: e.message })) });
  const busy = copy.isPending || !!data?.copying;
  const older = (data?.repos ?? []).reduce((sum, r) => sum + r.versions.reduce((n, v) => n + (v.bytes ?? 0), 0), 0);
  const { labelOf, noteOf } = useNames();
  const [refused, setRefused] = useState("");
  const choose = (typed: string) => {
    setRefused("");
    storeSetting("index_backup_dir", typed).then(() => notify(t("saved.plain")), (error: Error) => setRefused(`${typed}: ${error.message}`));
  };
  const config = data?.config as Copied | null | undefined;
  const parts = !folder || !data ? [] : [
    { id: "config", name: t("copies.config"), copied: config },
    ...data.repos.map(({ repo, copy: c }) => ({ id: `repo${repo}`, name: label(repo), copied: c as Copied | null })),
    ...data.drives.map(({ drive, path, copy: c }) => ({ id: drive, name: t("copies.drive", { drive: path ?? drive }), copied: c as Copied | null })),
  ];
  const passwords = !folder || !config?.ok || config.by_key ? "" : config.connections === null || config.connections === undefined ? t("copies.noPasswords") : config.without_password ? t("copies.unknownPasswords", { count: config.without_password }) : "";
  return (
    <>
      <Row name="index_keep_versions" note={[noteOf("index_keep_versions"), older ? t("copies.older", { size: format.size(older) }) : ""].join(" ")} />
      <Row name="index_backup_dir" below={(
        <>
          {refused && <Note role="alert" data-testid="copy-refused" className="mt-0.5 break-words text-danger">{refused}</Note>}
          {parts.flatMap(({ id, name, copied: c }) => (c ? [
            <Note key={id} className={cn("mt-0.5", !c.ok && "text-warn")}>{c.ok ? t(c.bytes ? "copies.doneSize" : "copies.done", { repo: name, when: format.moment(c.at ?? 0), size: format.size(c.bytes ?? 0) }) : t("copies.couldnt", { repo: name, reason: c.error ?? "" })}</Note>,
          ] : []))}
          {passwords && <Note className="mt-0.5">{passwords}</Note>}
          {data?.waiting.map(({ repo, error }) => <Note key={repo} className="mt-0.5 text-warn">{error ? t("copies.notConnected", { repo: label(repo), reason: error }) : t("copies.connecting", { repo: label(repo) })}</Note>)}
        </>
      )}>
        <span className="flex flex-wrap items-center gap-2"><SavedInput value={String(folder ?? "")} aria-label={labelOf("index_backup_dir")} data-testid="set-index_backup_dir" className="w-64" placeholder={t("empty.index_backup_dir")} onSave={choose} /><SetButton disabled={!folder || busy} onClick={() => copy.mutate()}>{t(busy ? "copies.copying" : "copies.now")}</SetButton></span>
      </Row>
      <Row name="take_over"><SetButton data-testid="take-over" onClick={showTakeOver}>{t("copies.takeOver")}</SetButton></Row>
    </>
  );
}

/** The way to the page that sets up the lists of the drives, and what was chosen there. */
function DriveLists() {
  const { t } = useTranslation(["settings", "drives"]);
  const { repo: opened } = useOpenPlace();
  // The page belongs to all backups, and opens in Backblaze's tab where there is no kopia repository
  const kopia = useKopiaRepo(opened);
  const { data: backblaze } = useQuery({ ...appQuery, select: (s) => s.repos.find((r) => repoKind(r) === "backblaze")?.id });
  const repo = kopia ?? backblaze;
  const { data: state } = useQuery(drivesStateQuery);
  const close = useClosePanel();
  const on = state?.set_up ? allDrives(state).filter((d) => d.on).length : 0;
  return (
    <Row name="drive_lists" below={on > 0 && <Note className="mt-1 text-ok">{t("drives:sum.on", { count: on })}</Note>}>
      <SetButton disabled={!repo || !state?.available} title={repo ? undefined : t("settings:rebuild.pick")} data-testid="open-drives" onClick={() => { close(); if (repo) openTab(repo, "excluded", { page: "setup" }); }}>{t(state?.set_up ? "settings:disk.change" : "settings:disk.setUp")}</SetButton>
    </Row>
  );
}

export function Indexing() {
  const { t } = useTranslation("settings");
  const { value: mode } = useValue("index_mode");
  // A server that can look for new backups when it is opened has a usual gap between two updates.
  const { standard: gap } = useValue("index_min_gap");
  const { value: at } = useValue("index_time");
  const { value: dashboard } = useValue("dashboard_mode");
  const { value: light } = useValue("light_mode");
  const { labelOf } = useNames();
  const { data: hasBackblaze } = useQuery({ ...appQuery, select: (s) => s.repos.some((r) => r.kind === "backblaze") });
  return (
    <>
      <NeedsKopia />
      <Intro>{t("intro.indexing")}</Intro>
      <Row name="index_mode" below={hasBackblaze && <Note>{t("backblazeOwn")}</Note>}>
        <Setting name="index_mode" only={gap === undefined ? ["daily", "interval", "off"] : undefined} />
      </Row>
      {(mode === "daily" || mode === "changes") && <Row name="index_time"><DayTime value={String(at)} label={labelOf("index_time")} onSave={(time) => void saveSetting("index_time", time)} /></Row>}
      {mode === "interval" && <Row name="index_interval" />}
      {mode === "changes" && <Row name="index_min_gap" />}
      <Row name="index_pause"><Pause /></Row>
      <Row name="dashboard_mode" />
      <Row name="index_all"><IndexAll /></Row>
      <Row name="full_rebuild"><FullRebuild /></Row>
      <Group>{t("groups.indexCopies")}</Group>
      <IndexCopies />
      <Group>{t("groups.refresh")}</Group>
      <Row name="light_mode" also={["light_interval"]}>
        <span className="flex flex-wrap gap-2"><Setting name="light_interval" disabled={light === "off"} /><Setting name="light_mode" /></span>
      </Row>
      <Row name="dashboard_refresh" />
      {dashboard === "interval" && <Row name="dashboard_interval" />}
    </>
  );
}

export function DiskScan() {
  const { t } = useTranslation("settings");
  const { value } = useValue("disk_lookup");
  const { data: lookup } = useQuery(diskLookupQuery);
  const { everything } = lookup ?? {};
  const known = everything?.supported !== false;
  // Where Everything doesn't exist, choosing it reads nothing.
  const mode = !known && value === "everything" ? "off" : String(value);
  const scans = mode === "auto" || mode === "scan";
  const using = !lookup ? "" : lookup.provider === "everything" ? t("disk.everything")
    : lookup.provider === "scan" ? [t("disk.scanner"), lookup.mode === "auto" && everything?.supported && !everything.running ? t(everything.installed ? "disk.notRunning" : "disk.notInstalled") : ""].filter(Boolean).join(" ")
      : lookup.note || t("disk.none");
  const about = [
    ...(mode === "everything" ? [t("disk.aboutEverything")] : []), ...(mode === "auto" ? [t("disk.aboutAuto")] : []), ...(scans ? [t("disk.aboutScanner")] : []),
  ];
  return (
    <>
      <Intro>{t("intro.diskscan")}</Intro>
      <DriveLists />
      <Row name="drive_gone_hours" />
      <JoinRow />
      <Group>{t("groups.withoutList")}</Group>
      <Row name="disk_lookup" note={about.map((line) => <span key={line} className="block">{line}</span>)} below={(
        <>
          {using && <Note className={cn("mt-1", lookup?.available ? "text-ok" : "text-warn")}>{using}</Note>}
          {everything?.supported && !everything.installed && (mode === "everything" || mode === "auto") && (
            <a href="https://www.voidtools.com/downloads/" target="_blank" rel="noopener noreferrer" className="mt-2 inline-flex h-(--ctl-h) items-center rounded-md border border-bd bg-surface px-2.5 text-(length:--fs-sm) hover:bg-hover">{t("disk.get")}</a>
          )}
        </>
      )}>
        <Setting name="disk_lookup" shown={mode} only={known ? undefined : ["scan", "off"]} />
      </Row>
      {scans && <Rows names={["disk_scan_budget", "disk_scan_background", "disk_count_drives", "disk_ignore_search", "disk_follow_links", "disk_scan_threads", "disk_sizes_minutes"]} />}
      {(mode === "auto" || mode === "everything") && <Row name="es_path" />}
      <Row name="excluded_tolerance" />
      <DiskPlaces />
    </>
  );
}

export function Advanced() {
  const { t } = useTranslation("settings");
  const saved = useSaved()?.kopialens;
  const { data: host } = useQuery(hostQuery);
  const memory = saved?.memory_auto;
  const threads = saved?.threads_auto;
  const field = fieldOf("duckdb_threads");
  const offered = field.kind === "pick" ? field.of.filter((n) => Number(n) <= (saved?.cpu_count || 64)) : [];
  return (
    <>
      <Intro>{t("intro.advanced")}</Intro>
      <Group first>{t("groups.indexing")}</Group>
      <Row name="duckdb_memory"><Setting name="duckdb_memory" names={memory ? { "": t("automaticIs", { value: memory.replace(/(\d)\s*([KMGT]B)$/i, "$1 $2") }) } : undefined} className="w-40" /></Row>
      <Row name="duckdb_threads" note={[t("threads.what"), ...(threads ? [t("threads.auto", { app: threads, worker: saved?.threads_worker ?? threads })] : []), t("threads.more")].join(" ")}>
        <Setting name="duckdb_threads" only={offered} names={threads ? { 0: t("automaticIs", { value: threads }) } : undefined} className="w-40" />
      </Row>
      <Rows names={["index_worker_timeout", "index_first_timeout", "index_wait_unreachable", "index_stall_timeout", "reindex_after_delete_delay", "remove_plan_cap", "index_retry_delay", "index_max_retries", "quit_indexing", "folder_prewarm_budget", "startup_delay", "rank_count", "listing_backend"]} />
      <Group>{t("groups.app")}</Group>
      <Row name="debug_log" note={<Trans t={t} i18nKey="debugLog" components={{ code: <code translate="no" /> }} />} />
      <Row name="experimental" />
      <Row name="control_api" />
      {!host?.docker && (
        <Row name="port" also={["control_port"]}>
          <span className="flex flex-wrap items-center gap-2 text-xs">
            <label className="flex items-center gap-1.5">{t("ports.app")}<Setting name="port" className="w-24" /></label><label className="flex items-center gap-1.5">{t("ports.control")}<Setting name="control_port" className="w-24" /></label>
          </span>
        </Row>
      )}
      <Row name="log_cleanup_days" note={<Trans t={t} i18nKey="logCleanup" components={{ code: <code translate="no" /> }} />} />
      <Rows names={["task_history_days", "task_routine_seconds", "task_routine_hours", "engine_takeback"]} />
    </>
  );
}

export const Experimental = () => {
  const { t } = useTranslation("settings");
  return <><Intro>{t("intro.experimental")}</Intro><Row name="exp_notes" /></>;
};

export function Updates() {
  const { t } = useTranslation("settings");
  const { data: preview, error, isFetching, refetch } = useQuery(usagePreviewQuery);
  const { data: update } = useQuery({ ...helpQuery, select: (h) => h.update });
  return (
    <>
      <Intro>{t("intro.updates")}</Intro>
      <Rows names={["update_check", "update_channel", "usage_stats"]} />
      <Row name="whats_sent" note={null} below={(
        <>
          <pre translate="no" className="mt-2 max-h-60 w-full overflow-auto rounded-md border border-bd bg-term p-2 font-mono text-(length:--fs-xs) whitespace-pre-wrap text-term-fg">
            {error ? t("sent.failed") : !preview ? t("sent.loading") : preview.sends ? JSON.stringify(preview.payload, null, 2) : t("sent.nothing")}
          </pre>
          <Note className="mt-1">{t("sent.kept")}</Note>
        </>
      )}>
        <Button disabled={isFetching} onClick={() => void refetch()}>{t("sent.refresh")}</Button>
      </Row>
      <Row name="check_now" note={null}><CheckNow checkedAt={update?.checked_at ?? null} /></Row>
    </>
  );
}

function CheckNow({ checkedAt }: { checkedAt: number | null }) {
  const { t } = useTranslation("settings");
  const { check, isChecking } = useUpdateCheck();
  return (
    <span className="flex items-center gap-2"><span className="text-xs text-muted">{checkedAt ? t("updates.checked", { when: format.time(checkedAt, true).shown }) : t("updates.never")}</span>
      <SetButton disabled={isChecking} data-testid="check-updates" onClick={check}>{t(isChecking ? "updates.checking" : "updates.now")}</SetButton></span>
  );
}

export function BackblazeSettings() {
  const { t } = useTranslation("settings");
  const { data: found } = useQuery(foundBackblazeQuery);
  const { noteOf } = useNames();
  const add = useMutation({ mutationFn: addBackblaze, onSuccess: () => notify(t("backblaze.added")), onError: notifyFailure });
  return (
    <>
      {found && !found.added && (
        <Between>
          <Callout className="flex flex-wrap items-center gap-2" data-testid="bz-not-added">
            <span className="min-w-0 flex-1">{found.found ? found.this_computer === false ? t("backblaze.foundOther", { computer: found.computer ?? "" }) : t("backblaze.foundHere") : t("backblaze.notFound")}</span>
            {found.found && <Button look="primary" disabled={add.isPending} onClick={() => add.mutate()}>{t("backblaze.add")}</Button>}
          </Callout>
        </Between>
      )}
      <Row name="updates" />
      <Row name="bzdata_path"><Setting name="bzdata_path" placeholder={found?.default || t("backblaze.placeholder")} /></Row>
      <Row name="computer" note={[noteOf("computer"), found?.computer ? t("backblaze.calledIt", { computer: found.computer }) : ""].filter(Boolean).join(" ")} />
      <Row name="store" />
      <Row name="bz_reindex_min_gap" />
      <Row name="history_days"><label className="flex items-center gap-2 text-xs text-muted"><Setting name="history_days" className="w-24" />{t("units.days")}</label></Row>
      <Row name="collapse_prefixes" hint={<span className="ml-1.5 text-(length:--fs-xs) text-muted">{t("advancedMark")}</span>}><Setting name="collapse_prefixes" placeholder={"D:\\Kopia, E:\\Backups\\Kopia"} /></Row>
    </>
  );
}
