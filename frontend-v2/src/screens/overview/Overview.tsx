import { SquaresFour } from "@phosphor-icons/react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { appQuery, repoKind, useKopiaRepo } from "@/data/app";
import { jobsQuery } from "@/data/jobs";
import { recoveryQuery } from "@/data/recovery";
import { useTabQuery } from "@/data/tabQuery";
import { useNow } from "@/look/now";
import { openNewBackup, useNewBackupName } from "@/screens/newbackup/open";
import { Button } from "@/ui/Button";
import { Help } from "@/ui/Help";
import { Loading } from "@/ui/Loading";
import { ProMark, proAllows } from "@/ui/pro";
import { Board } from "./board/Board";
import { CARDS } from "./cards/cards";
import { useAlerts } from "./facts/dismissed";
import { showUnsaved } from "@/panels/excluded/Unsaved";
import { missingOf, useDrives } from "./facts/drives";
import { lateKey } from "./facts/folders";
import { countedOf, usePlaces } from "./facts/places";
import { useRuns, withRuns } from "./facts/runs";
import { useTroubles } from "./facts/troubles";
import { GettingStarted } from "./GettingStarted";
import { Headline } from "./Headline";

const MINUTE = 60_000;

/**
 * Every backup at a glance, whichever repository is open. It has three layers that don't know each other:
 * `facts` ask and work things out, `cards` draw them, and `board` says which cards stand where.
 */
export function Overview({ repo }: { repo: string }) {
  const { t } = useTranslation(["overview", "newbackup"]);
  const newBackup = useNewBackupName();
  const now = useNow(MINUTE);
  const asked = usePlaces(now);
  const runs = useRuns(asked);
  const all = asked && withRuns(asked, runs, now);
  const places = all && countedOf(all);
  const { data: isRunning = false } = useTabQuery({ ...jobsQuery, select: (jobs) => jobs.some((j) => j.kind === "snapshot_create" && j.state === "running") });
  const alerts = useAlerts(useTroubles(places ?? [], now), now);
  const { data: canStart = false } = useTabQuery({ ...appQuery, select: (s) => s.repos.some((r) => r.id === repo && repoKind(r) === "kopia" && !r.demo) });
  const kopia = useKopiaRepo(repo);
  const { data: backblaze = null } = useTabQuery({ ...appQuery, select: (s) => s.repos.find((r) => repoKind(r) === "backblaze")?.id ?? null });
  // Somebody with Backblaze alone finds the drives in its own tabs, and gets cards that are about it. A repository behind a kopia server isn't alone
  const { data: isAlone = false } = useTabQuery({ ...appQuery, select: (s) => s.repos.length > 0 && s.repos.every((r) => repoKind(r) === "backblaze") });
  const home = kopia ?? backblaze;
  const drives = useDrives();
  const { data: recovery } = useTabQuery(recoveryQuery);
  const [arranging, setArranging] = useState(false);
  if (!all || !places) return <Loading />;
  const known = new Set(alerts.dismissed.flatMap((x) => (x.kind === "late" ? x.rows.map((r) => lateKey(x.place.id, r.source)) : [])));
  const facts = { places, all, runs, known, drives, recovery, home, isAlone, now };
  const showMissing = () => { if (kopia !== null) showUnsaved(kopia, "missing"); };
  return (
    <div className="h-full overflow-auto" data-testid="overview">
      <div className="mx-auto max-w-[110rem] space-y-3 pb-4">
        <Headline places={places} alerts={alerts} now={now} isRunning={isRunning} missing={missingOf(drives)[0]} onMissing={showMissing} home={home} tools={
          <>
            <Button icon={SquaresFour} aria-pressed={arranging} data-testid="arrange" onClick={() => { if (arranging || proAllows("dashboard", repo)) setArranging(!arranging); }}>{t("overview:arrange.open")}<ProMark feature="dashboard" repo={repo} /></Button>
            {canStart && <Button look="primary" data-testid="new-snapshot" onClick={() => openNewBackup(repo)}>{t(newBackup)}</Button>}
            <Help docs="dashboard" className="self-center">{t("overview:help")}</Help>
          </>
        } />
        <GettingStarted places={places} now={now} />
        <Board name="overview" arranging={arranging} onDone={() => setArranging(false)}
          cards={CARDS.filter((c) => c.about === "both" || (c.about === "backblaze") === isAlone).map(({ Body, ...card }) => ({ ...card, title: t(`overview:cards.${card.id}`), body: <Body {...facts} /> }))} />
      </div>
    </div>
  );
}
