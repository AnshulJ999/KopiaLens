import { SquaresFour } from "@phosphor-icons/react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { appQuery, repoKind } from "@/data/app";
import { jobsQuery } from "@/data/jobs";
import { useTabQuery } from "@/data/tabQuery";
import { useNow } from "@/look/now";
import { openNewBackup, useNewBackupName } from "@/screens/newbackup/open";
import { Button } from "@/ui/Button";
import { Loading } from "@/ui/Loading";
import { Board } from "./board/Board";
import { CARDS } from "./cards/cards";
import { useAlerts } from "./facts/dismissed";
import { usePlaces } from "./facts/places";
import { useRuns, withRuns } from "./facts/runs";
import { useTroubles } from "./facts/troubles";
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
  const known = usePlaces(now);
  const runs = useRuns(known);
  const places = known && withRuns(known, runs, now);
  const { data: isRunning = false } = useTabQuery({ ...jobsQuery, select: (jobs) => jobs.some((j) => j.kind === "snapshot_create" && j.state === "running") });
  const alerts = useAlerts(useTroubles(places ?? [], now), now);
  const { data: canStart = false } = useTabQuery({ ...appQuery, select: (s) => s.repos.some((r) => r.id === repo && repoKind(r) === "kopia" && !r.demo) });
  const [arranging, setArranging] = useState(false);
  if (!places) return <Loading />;
  const facts = { places, runs, now };
  return (
    <div className="h-full overflow-auto" data-testid="overview">
      <div className="mx-auto max-w-[110rem] space-y-3 pb-4">
        <Headline places={places} alerts={alerts} now={now} isRunning={isRunning} tools={
          <>
            <Button icon={SquaresFour} aria-pressed={arranging} data-testid="arrange" onClick={() => setArranging(!arranging)}>{t("overview:arrange.open")}</Button>
            {canStart && <Button look="primary" data-testid="new-snapshot" onClick={() => openNewBackup(repo)}>{t(newBackup)}</Button>}
          </>
        } />
        <Board name="overview" arranging={arranging} onDone={() => setArranging(false)}
          cards={CARDS.map(({ Body, ...card }) => ({ ...card, title: t(`overview:cards.${card.id}`), body: <Body {...facts} /> }))} />
      </div>
    </div>
  );
}
