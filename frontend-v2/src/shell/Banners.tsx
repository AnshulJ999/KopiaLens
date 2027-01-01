import { useQuery } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { ApiError } from "@/api/client";
import { isWebDemo } from "@/boot";
import { appQuery, type Repo, repoKind } from "@/data/app";
import { engineQuery } from "@/data/engine";
import { queryClient } from "@/data/client";
import { useStartsByItself } from "@/data/firstIndex";
import { indexStatusQuery, startIndex } from "@/data/indexStatus";
import { jobsQuery } from "@/data/jobs";
import { isKeyWanted, recoveryQuery, skipKey } from "@/data/recovery";
import { dismissFileNotice, dismissIndexNotice, dismissUnlisted, fileNoticesQuery, indexNoticesQuery, type SnapshotsBack, useTrouble } from "@/data/notices";
import { EVERY_SOURCE, useSourceName } from "@/data/owners";
import { useRepoLabel } from "@/data/repoNames";
import { snapshotListQuery } from "@/data/snapshots";
import * as format from "@/format/format";
import { ApprovalBanner } from "@/panels/approvals/Approvals";
import { showIndexing } from "@/panels/indexing/Indexing";
import { showNewKey } from "@/panels/recovery/NewKey";
import { showAddRepository } from "@/panels/repository/open";
import { showWhoRuns } from "@/panels/repository/WhoRuns";
import { openSettings } from "@/panels/settings/openSettings";
import { showDeleteOldCopies, showDeleteSnapshots } from "@/panels/snapshots/DeleteSnapshots";
import { recall, remember } from "@/state/browser";
import { Banner } from "@/ui/Banner";
import { Button } from "@/ui/Button";
import { notifyFailure } from "@/ui/notice";
import { SetupBanner } from "./NoRepository";

const FILES = ["settings", "repos", "users"] as const;

/** KopiaLens was quit or has crashed while its page is open. Without a word, old figures would pass for today's. */
function NoAnswer() {
  const { t } = useTranslation("banners");
  const { error } = useQuery(jobsQuery);
  if (!(error instanceof ApiError) || !error.unreachable) return null;
  return <Banner data-testid="no-answer" title={t("noAnswer.title")} note={t("noAnswer.note")} />;
}

/** kopia has data here but KopiaLens hasn't read it yet: said once, instead of on every empty page. */
function NeverIndexed({ repo }: { repo: string }) {
  const { t } = useTranslation("banners");
  const { data } = useQuery(indexStatusQuery(repo));
  const { data: kl } = useQuery({ ...appQuery, select: (s) => s.settings.kopialens });
  const isNew = useStartsByItself(repo);
  if (!data?.never_indexed || isNew) return null;
  if (data.building) {
    const lacksPassword = data.progress?.slow?.why === "password";
    return (
      <Banner title={t("indexing.title")} note={t(lacksPassword ? "indexing.slow" : "indexing.note")}>
        <Button data-testid="show-index-progress" onClick={() => showIndexing(repo)}>{t(lacksPassword ? "indexing.password" : "indexing.show")}</Button>
      </Banner>
    );
  }
  const mode = kl?.index_mode ?? "daily";
  const note = mode === "off" ? t("notIndexed.off") : mode === "interval" ? t("notIndexed.interval") : t("notIndexed.daily", { time: format.timeOfDay(String(kl?.index_time ?? "23:00")) });
  return <Banner title={t("notIndexed.title")} note={note}><Button look="primary" onClick={() => void startIndex(repo).catch(notifyFailure)}>{t("notIndexed.start")}</Button></Banner>;
}

/** KopiaLens makes this repository's backups but can't right now. Not while KopiaUI is handing over. */
function BackupsStopped({ repo }: { repo: string }) {
  const { t } = useTranslation(["banners", "backups"]);
  const { data: engine } = useQuery({ ...engineQuery, select: (s) => s.repos.find((r) => r.repo === repo) });
  if (!engine || engine.choice !== "kopialens" || engine.until_restart) return null;
  const whoRuns = <Button onClick={() => showWhoRuns(repo)}>{t("backups:whoRuns")}</Button>;
  if (engine.state === "blocked") return <Banner tone="danger" data-testid="engine-banner" title={t("blocked.title", { conflict: engine.conflict ?? "" })} note={t("blocked.note")}>{whoRuns}</Banner>;
  if (engine.state !== "failed") return null;
  const again = engine.retry_at ? ` ${t("stopped.again", { when: format.time(engine.retry_at, true).shown })}` : "";
  return <Banner tone="danger" data-testid="engine-banner" title={t("stopped.title")} note={(engine.error ?? "") + again}>{whoRuns}</Banner>;
}

/** Deleted snapshots that kopia lists again. They go through the same preview and question as any other delete. */
function CameBack({ notice: { id, repo, kind, snapshots: ids }, children }: { notice: SnapshotsBack; children: ReactNode }) {
  const { t } = useTranslation("banners");
  const label = useRepoLabel();
  const sourceName = useSourceName(repo);
  const what = kind === "files-back" ? "files" : "snapshots";
  const remove = async () => {
    const { snapshots } = await queryClient.fetchQuery({ ...snapshotListQuery(repo, EVERY_SOURCE), staleTime: 0 });
    // Retention can have taken some of them, or their newer copies, since this was drawn
    const now = (await queryClient.fetchQuery({ ...indexNoticesQuery, staleTime: 0 })).find((n) => n.id === id);
    const still = now && now.kind !== "recovered" ? now.snapshots : [];
    const rows = snapshots.filter((s) => still.includes(s.id)).map((s) => ({ ...s, repo, sourceName: sourceName(s.source) }));
    if (rows.length) (kind === "files-back" ? showDeleteOldCopies : showDeleteSnapshots)(rows);
  };
  return (
    <Banner data-testid="came-back" title={t(`back.${what}.title`, { count: ids.length, repo: label(repo) })} note={t(`back.${what}.note`)}>
      <Button data-testid="remove-came-back" onClick={() => void remove().catch(notifyFailure)}>{t(`back.${what}.remove`)}</Button>
      {children}
    </Banner>
  );
}

/** A newer KopiaLens has used this data. It goes on working here, so this is said once and never stands in the way. */
function NewerData() {
  const { t } = useTranslation(["banners", "common"]);
  const { data } = useQuery({ ...appQuery, select: (s) => s.data });
  const [seen, setSeen] = useState(() => recall("kl-newer-data-seen", ""));
  if (!data?.newer || seen === String(data.version)) return null;
  const putAway = () => { remember("kl-newer-data-seen", String(data.version)); setSeen(String(data.version)); };
  return <Banner tone="plain" data-testid="newer-data" title={t("newerData.title")} note={t("newerData.note")}><Button look="quiet" onClick={putAway}>{t("common:dismiss")}</Button></Banner>;
}

/** A recovery key from before the one that opens the backups, too. Asked once. */
function OlderKey() {
  const { t } = useTranslation("banners");
  const { data } = useQuery({ ...recoveryQuery, enabled: !isWebDemo });
  if (!data?.old_key || !isKeyWanted(data)) return null;
  return (
    <Banner tone="plain" data-testid="older-key" title={t("olderKey.title")} note={t("olderKey.note")}>
      <Button look="primary" data-testid="older-key-new" onClick={() => showNewKey()}>{t("olderKey.create")}</Button>
      <Button look="quiet" data-testid="older-key-later" onClick={() => void skipKey().catch(notifyFailure)}>{t("olderKey.later")}</Button>
    </Banner>
  );
}

/** What concerns the whole page, above the open tab. `hasAlerts`: the page says itself which backups are in trouble. */
export function Banners({ open, hasAlerts }: { open: Repo; hasAlerts: boolean }) {
  const { t } = useTranslation(["banners", "common"]);
  const { data: files = [] } = useQuery(fileNoticesQuery);
  const { data: indexes = [] } = useQuery(indexNoticesQuery);
  const unlisted = useTrouble((s) => s.unlisted);
  const kind = repoKind(open);
  const label = useRepoLabel();
  const dismiss = (run: () => Promise<void> | void) => <Button look="quiet" onClick={() => void run()?.catch(notifyFailure)}>{t("common:dismiss")}</Button>;
  const fileName = (file: string) => { const known = FILES.find((f) => file === `${f}.json`); return known ? t(`files.${known}`) : file; };
  return (
    <div className="flex shrink-0 flex-col gap-2 empty:hidden not-empty:pb-2 phone:max-h-[40vh] phone:overflow-auto">
      <NoAnswer />
      {open.sample && <Banner tone="plain" title={t("sample")}>{!isWebDemo && <Button look="primary" onClick={showAddRepository}>{t("banners:connect")}</Button>}</Banner>}
      <SetupBanner />
      <NewerData />
      <OlderKey />
      {files.map((n) => (
        <Banner key={n.id} note={n.kept_as && t("file.kept", { name: n.kept_as })}
          title={n.kind === "recovered" ? t("file.recovered", { file: fileName(n.file), when: format.moment(n.backup_at ?? "") }) : t("file.reset", { file: fileName(n.file) })}>
          <Button onClick={() => openSettings("config")}>{t("banners:file.open")}</Button>
          {dismiss(() => dismissFileNotice(n.id))}
        </Banner>
      ))}
      <ApprovalBanner onShowAll={() => openSettings("tokens")} />
      {!hasAlerts && unlisted.map((n) => <Banner key={n.repo} data-testid="listing-failed-notice" title={t("unlisted", { name: n.name })} note={n.reason}><Button onClick={() => openSettings("repositories")}>{t("banners:repoSettings")}</Button>{dismiss(() => dismissUnlisted(n.repo))}</Banner>)}
      {indexes.map((n) => (n.kind !== "recovered" ? <CameBack key={n.id} notice={n}>{dismiss(() => dismissIndexNotice(n.id))}</CameBack> :
        <Banner key={n.id} data-testid="index-recovered-notice" note={t("index.note")}
          title={n.version_at ? t("index.from", { repo: label(n.repo), when: format.moment(n.version_at) }) : t("index.last", { repo: label(n.repo) })}>
          {dismiss(() => dismissIndexNotice(n.id))}
        </Banner>
      ))}
      {kind === "kopia" && !open.demo && <NeverIndexed repo={open.id} />}
      {kind !== "backblaze" && !hasAlerts && <BackupsStopped repo={open.id} />}
      {kind === "server" && <Banner tone="plain" title={t("server.title")} note={t("server.note")} />}
    </div>
  );
}
