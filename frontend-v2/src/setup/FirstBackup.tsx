import { useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Repo } from "@/data/app";
import { runsHere } from "@/data/backups";
import { engineQuery } from "@/data/engine";
import * as format from "@/format/format";
import { nameOf } from "@/format/paths";
import { useDesign } from "@/look/design";
import { choose, useChoices } from "@/screens/newbackup/choices";
import { placesQuery } from "@/screens/newbackup/facts";
import { startBackups } from "@/screens/newbackup/finish";
import { Leave } from "@/screens/newbackup/parts/Leave";
import { setsOf, What } from "@/screens/newbackup/parts/What";
import { Warnings } from "@/screens/newbackup/parts/Warnings";
import { useRuns, When } from "@/screens/newbackup/parts/When";
import { usePlan } from "@/screens/newbackup/usePlan";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { Note } from "@/ui/parts";
import { Summary, useEngines } from "./Finish";
import { Page, Space } from "./parts";
import { goOn, goTo, useSetup } from "./state";

const set = useSetup.setState;
const PARTS = [["what", What], ["leave", Leave], ["when", When]] as const;

/**
 * The first backup of a repository that was made in this setup, made of the parts of the New backup
 * page and filled in with what suits most people. Nothing starts before the summary.
 */
export function FirstBackup({ repo }: { repo: Repo }) {
  const { t } = useTranslation(["setup", "newbackup", "common"]);
  const plan = usePlan(repo.id);
  const { data: places } = useQuery(placesQuery(repo.id));
  const oneByOne = useDesign<"first" | "steps" | "page" | "today">("suway", "first") === "steps";
  const [at, setAt] = useState(0);
  // Someone new has nothing else that would run the backups.
  useEngines([repo]);
  useEffect(() => {
    if (!places || useSetup.getState().suggested) return;
    set({ suggested: true });
    const [usual] = setsOf(places);
    if (usual && !useChoices.getState().folders.length) choose({ folders: usual.folders });
  }, [places]);
  const { left, out, isMeasuring } = plan.figures;
  const shown = oneByOne ? PARTS.slice(at, at + 1) : PARTS;
  const isLast = !oneByOne || at === PARTS.length - 1;
  const hasFolders = plan.folders.length > 0;
  return (
    <Page title={t("newbackup:name.first")} lead={t("setup:first.lead")} gap="space-y-6" data-testid="setup-first"
      footer={<>
        <Button onClick={() => (oneByOne && at > 0 ? setAt(at - 1) : goTo("protect"))}>{t("common:back")}</Button>
        <Button look="quiet" data-testid="setup-no-backup" onClick={() => { set({ firstLater: true }); goOn("start"); }}>{t("setup:first.skip")}</Button><Space />
        {hasFolders && left !== null && <span className={cn("text-xs tabular-nums", isMeasuring && "kl-waiting")} data-testid="setup-size"><b className="font-medium">{t("newbackup:toBackUp", { size: format.size(left) })}</b>{out > 0 && <span className="text-muted"> · {t("newbackup:sum.leftOut", { size: format.size(out) })}</span>}</span>}
        <Button look="primary" data-testid="setup-next" disabled={!hasFolders || (isLast && !plan.isReady)} onClick={() => { if (!isLast) return setAt(at + 1); set({ firstLater: false }); goOn("start"); }}>{t("setup:continue")}</Button>
      </>}>
      {shown.map(([id, Body]) => <section key={id} className="@container space-y-2" data-testid={`part-${id}`}><h2 className="font-medium">{t(`newbackup:part.${id}`)}</h2><Body {...plan} /></section>)}
      {hasFolders && <div className="space-y-2"><Warnings plan={plan} />{isLast && <Note>{t("setup:first.note")}</Note>}</div>}
    </Page>
  );
}

/** The summary with the first backup in it, which starts when setup is done. */
export function FirstSummary({ repo }: { repo: Repo }) {
  const { t } = useTranslation(["setup", "newbackup"]);
  const plan = usePlan(repo.id);
  const { data: byServer = false } = useQuery({ ...engineQuery, select: (s) => runsHere(s.repos.find((r) => r.repo === repo.id)) });
  const { left, out } = plan.figures;
  const { when, keep, choices, folders, isReady } = plan;
  const runsWhen = useRuns();
  const size = left === null ? "" : ` (${format.size(left)})`;
  const runs = when === "follow" ? t("setup:first.follows") : runsWhen(when, choices);
  return (
    <Summary first={{
      isReady, start: () => startBackups(plan, byServer), warnings: <Warnings plan={plan} />,
      rows: [
        [t("setup:first.backsUp"), folders.map((f) => nameOf(f.path) || f.path).join(", ") + size],
        ...(out > 0 ? [[t("setup:first.leavesOut"), format.size(out)] as const] : []),
        [t("newbackup:sum.runs"), runs],
        [t("newbackup:sum.kept"), keep === "follow" ? t("setup:first.follows") : t(`newbackup:keep.${keep}.short`)],
      ],
    }} />
  );
}
