import { create } from "zustand";
import { appQuery } from "@/data/app";
import { lookAgain, pauseBackups, PAUSES, pauseFolder, resumeFolder, runsHere, stopFolder } from "@/data/backups";
import { queryClient } from "@/data/client";
import { engineQuery } from "@/data/engine";
import { folderOf } from "@/data/owners";
import * as format from "@/format/format";
import { startJob } from "@/panels/job/job";
import { savePrefs } from "@/state/prefs";
import { i18next } from "@/text/i18n";
import type { Text } from "@/text/text";
import { ask } from "@/ui/confirm/confirm";
import { notify, notifyFailure, notifyWarning } from "@/ui/notice";

const t = i18next.getFixedT(null, "backups");
const settings = () => queryClient.getQueryData(appQuery.queryKey)?.settings.kopialens ?? {};
const repoName = (id: string) => queryClient.getQueryData(appQuery.queryKey)?.repos.find((r) => r.id === id)?.name ?? id;

/** Folders whose "Snapshot now" was clicked and not yet answered; on a folder that can't be reached this takes a while. */
export const useStarting = create<{ sources: ReadonlySet<string> }>()(() => ({ sources: new Set() }));
export const startingKey = (repo: string, source: string): string => `${repo}|${source}`;

async function whileStarting(key: string, start: () => Promise<unknown>): Promise<void> {
  useStarting.setState((s) => ({ sources: new Set([...s.sources, key]) }));
  try {
    await start();
  } finally {
    useStarting.setState((s) => ({ sources: new Set([...s.sources].filter((k) => k !== key)) }));
  }
}

/**
 * Backs up one folder now. Where KopiaLens makes the backups, its own kopia server does it, with live
 * progress in the table. That server skips a paused folder, so there and everywhere else it is a job.
 */
export async function snapshotNow(repo: string, source: string, paused: boolean): Promise<void> {
  const key = startingKey(repo, source);
  if (useStarting.getState().sources.has(key)) return;
  const folder = folderOf(source);
  const here = !paused && runsHere(queryClient.getQueryData(engineQuery.queryKey)?.repos.find((r) => r.repo === repo));
  let description = "";
  if (settings().ask_snapshot_now !== false) {
    const answer = await ask({
      title: t(here ? "now.titleHere" : "now.title"),
      facts: [[t("folder"), folder], ...(here ? [] : [[t("source"), source] as const]), [t("repository"), repoName(repo)], ...(paused ? [[t("schedule"), t("staysPaused")] as const] : [])],
      note: t("now.note"),
      confirm: t(here ? "now.confirmHere" : "now.confirm"),
      offerDontAsk: true,
      ...(!here && { input: { label: t("description"), placeholder: t("descriptionHint") } }),
    });
    if (!answer) return;
    description = answer.value;
    if (answer.dontAsk) {
      savePrefs({ ask_snapshot_now: false }).catch(notifyFailure);
      notify(t("now.wontAsk"));
    }
  }
  const quiet = settings().snapshot_progress === "button";
  await whileStarting(key, () => startJob("snapshot_create", repo, here ? { source, via_server: true } : { source, description }, folder, { quiet }));
  lookAgain(repo, 1000);
}

export async function stopBackup(repo: string, source: string): Promise<void> {
  if (!await ask({ title: t("stop.title"), facts: [[t("folder"), folderOf(source)]], confirm: t("stop.confirm"), danger: true })) return;
  await stopFolder(repo, source).then(() => notify(t("stop.stopping")), notifyFailure);
}

/** What a pause menu offers, the last one asking for a time. */
export const pauseChoices: readonly { id: string; label: Text }[] = [
  ...PAUSES.map((hours) => ({ id: String(hours), label: { key: `backups:pause.for.${hours}` } as Text })),
  { id: "custom", label: { key: "backups:pause.for.custom" } },
];

const local = (d: Date) => new Date(d.getTime() - d.getTimezoneOffset() * 60_000).toISOString().slice(0, 16);

/** The hours behind a choice; null when the question for a time was cancelled. */
export async function hoursOf(choice: string, title: string): Promise<number | null> {
  if (choice !== "custom") return Number(choice);
  const answer = await ask({
    title, confirm: t("pause.confirm"),
    input: { label: t("pause.until"), type: "datetime-local", value: local(new Date(Date.now() + 2 * 86_400_000)), min: local(new Date()) },
  });
  if (!answer?.value) return null;
  const hours = (new Date(answer.value).getTime() - Date.now()) / 3_600_000;
  if (hours > 0) return Math.min(hours, 24 * 366);
  notifyWarning(t("pause.past"));
  return null;
}

export async function pauseAll(choice: string): Promise<void> {
  const hours = await hoursOf(choice, t("pause.all"));
  if (hours !== null) await pauseBackups(null, hours).then(() => notify(t("pause.paused")), notifyFailure);
}

export async function pauseRepo(repo: string, choice: string): Promise<void> {
  const hours = await hoursOf(choice, t("pause.repo"));
  if (hours !== null) await pauseBackups(repo, hours).then(() => notify(t("pause.pausedRepo")), notifyFailure);
}

export async function pauseOne(repo: string, source: string, choice: string, runningNow: boolean): Promise<void> {
  const folder = folderOf(source);
  const hours = await hoursOf(choice, t("pause.one", { folder }));
  if (hours === null) return;
  if (runningNow) {
    const until = hours ? t("pause.untilTime", { when: format.moment(Date.now() / 1000 + hours * 3600) }) : t("pause.untilResume");
    if (!await ask({ title: t("pause.folder"), facts: [[t("folder"), folder], [t("paused"), until]], callout: t("pause.stops"), confirm: t("pause.button") })) return;
  }
  await pauseFolder(repo, source, hours).then(() => notify(t("pause.pausedOne", { folder })), notifyFailure);
}

export const resumeOne = (repo: string, source: string): Promise<void> =>
  resumeFolder(repo, source).then(() => notify(t("pause.resumedOne", { folder: folderOf(source) })), notifyFailure);
