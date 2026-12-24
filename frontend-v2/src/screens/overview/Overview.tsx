import { SquaresFour } from "@phosphor-icons/react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { appQuery, repoKind } from "@/data/app";
import { useTabQuery } from "@/data/tabQuery";
import { useNow } from "@/look/now";
import { NewSnapshot } from "@/panels/source/NewSnapshot";
import { Button } from "@/ui/Button";
import { Loading } from "@/ui/Loading";
import { showPanel } from "@/ui/panel/open";
import { Board } from "./board/Board";
import { CARDS } from "./cards/cards";
import { usePlaces } from "./facts/places";
import { useRuns } from "./facts/runs";
import { useTroubles } from "./facts/troubles";
import { Headline } from "./Headline";

const MINUTE = 60_000;

/**
 * Every backup at a glance, whichever repository is open. It has three layers that don't know each other:
 * `facts` ask and work things out, `cards` draw them, and `board` says which cards stand where.
 */
export function Overview({ repo }: { repo: string }) {
  const { t } = useTranslation(["overview", "sources"]);
  const now = useNow(MINUTE);
  const places = usePlaces(now);
  const runs = useRuns(places);
  const troubles = useTroubles(places ?? [], now);
  const { data: canStart = false } = useTabQuery({ ...appQuery, select: (s) => s.repos.some((r) => r.id === repo && repoKind(r) === "kopia" && !r.demo) });
  const [arranging, setArranging] = useState(false);
  if (!places) return <Loading />;
  const facts = { places, runs, now };
  return (
    <div className="h-full overflow-auto" data-testid="overview">
      <div className="mx-auto max-w-[110rem] space-y-3 pb-4">
        <Headline places={places} troubles={troubles} now={now} tools={
          <>
            <Button icon={SquaresFour} aria-pressed={arranging} data-testid="arrange" onClick={() => setArranging(!arranging)}>{t("overview:arrange.open")}</Button>
            {canStart && <Button look="primary" data-testid="new-snapshot" onClick={() => showPanel((close) => <NewSnapshot repo={repo} onClose={close} />)}>{t("sources:new.open")}</Button>}
          </>
        } />
        <Board name="overview" arranging={arranging} onDone={() => setArranging(false)}
          cards={CARDS.map(({ Body, ...card }) => ({ ...card, title: t(`overview:cards.${card.id}`), body: <Body {...facts} /> }))} />
      </div>
    </div>
  );
}
