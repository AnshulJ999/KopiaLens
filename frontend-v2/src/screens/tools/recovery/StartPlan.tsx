import { useState } from "react";
import { useTranslation } from "react-i18next";
import { drivesStateQuery, type ListedDrive } from "@/data/drives";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { nameOf, separatorOf, withoutEnd } from "@/format/paths";
import { Button } from "@/ui/Button";
import { Choice } from "@/ui/Choice";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Callout, Facts, Field, Input, Named, Note } from "@/ui/parts";
import { pickFolder } from "@/ui/pickFolder";
import { driveName, lostQuery, needsOf, openTool, pathOn, previewQuery, startRecovery } from "../data";
import type { Entry } from "./table";

interface Wanted { repo: string; drive: ListedDrive; day: number; folder: string; isTrial: boolean; /** What lies at the top of the drive, to choose one folder from. */ choices?: readonly Entry[] }

/** The free space of the drive a path is on; null where nobody can say. */
export function useFree(path: string): number | null {
  const { data: state } = useTabQuery(drivesStateQuery);
  const at = path.toLowerCase();
  const on = state?.drives.filter((d) => d.here && at.startsWith(withoutEnd(d.path).toLowerCase())).toSorted((a, b) => b.path.length - a.path.length)[0];
  return on && on.total !== null && on.used !== null ? on.total - on.used : null;
}

/** A small folder that is wholly in a backup makes a quick trial. */
const SMALL = 2e9;
function suggested(choices: readonly Entry[]): string {
  const some = choices.filter((e) => e.is_dir && e.sums.kopia[0] > 0);
  const small = some.filter((e) => e.sums.all[1] <= SMALL).toSorted((a, b) => b.sums.kopia[1] - a.sums.kopia[1]);
  return (small[0] ?? some.toSorted((a, b) => a.sums.all[1] - b.sums.all[1])[0])?.name ?? "";
}

function Buttons({ off, isTrial, start }: { off: boolean; isTrial: boolean; start: () => Promise<boolean> }) {
  const { t } = useTranslation(["tools", "common"]);
  const close = useClosePanel();
  const [busy, setBusy] = useState(false);
  const go = async () => { setBusy(true); if (await start()) close(); else setBusy(false); };
  return (
    <>
      <Button onClick={close}>{t("common:cancel")}</Button>
      <Button look="primary" data-testid="start-recovery" disabled={off || busy} onClick={() => void go()}>{busy ? t("tools:recovery.start.starting") : t(isTrial ? "tools:recovery.start.goTrial" : "tools:recovery.start.go")}</Button>
    </>
  );
}

function StartPlan({ repo, drive, day, folder: first, isTrial, choices = [], onClose }: Wanted & { onClose: () => void }) {
  const { t } = useTranslation(["tools", "files", "folders"]);
  const [folder, setFolder] = useState(isTrial && !first ? suggested(choices) : first);
  const [place, setPlace] = useState("");
  const [refused, setRefused] = useState("");
  const { data } = useTabQuery({ ...lostQuery(repo, { drive: drive.id, day, folder }), enabled: !isTrial || folder !== "" });
  const { data: plan } = useTabQuery({ ...previewQuery(repo, { drive: drive.id, day, folder }), enabled: !isTrial || folder !== "" });
  const free = useFree(place);
  const name = driveName(drive.path);
  const needs = plan ? needsOf(plan) - (isTrial ? plan.sums.backblaze[1] : 0) : null;
  // A trial gets a folder of its own, so that all of it can be thrown away again
  const target = !isTrial || !place ? place : `${withoutEnd(place)}${separatorOf(place)}${nameOf(folder.replaceAll("/", separatorOf(place)))}`;
  const start = async () => {
    setRefused("");
    try {
      const plan = await startRecovery({ drive: drive.id, target: target.trim(), trial: isTrial, ...(day && { snapshot: day }), ...(folder && { path: folder }) });
      openTool(repo, "recovery", { plan: plan.id });
      return true;
    } catch (error) {
      setRefused((error as Error).message);
      return false;
    }
  };
  const folders = [...new Set([...(folder.includes("/") ? [folder] : []), ...choices.filter((e) => e.is_dir && e.sums.kopia[0] > 0).map((e) => e.name), ...(folder ? [folder] : [])])];
  const files = data?.sums.kopia[0] ?? 0;
  return (
    <Panel id="start-recovery" size="medium" title={t(isTrial ? "tools:recovery.start.titleTrial" : "tools:recovery.start.title", { drive: name })} docs="drive-recovery" onClose={onClose}
      subtitle={t(isTrial ? "tools:recovery.start.aboutTrial" : "tools:recovery.start.about")}
      footer={{ end: <Buttons off={!place.trim() || (isTrial && !folder)} isTrial={isTrial} start={start} /> }}>
      <div className="space-y-3.5 p-4">
        {isTrial && <Named label={t("tools:recovery.start.folder")}><Choice label={t("tools:recovery.start.folder")} value={folder} className="w-full" choices={folders.map((id) => ({ id, label: pathOn(drive.path, id) }))} onChoose={setFolder} /></Named>}
        <div className="flex items-end gap-2">
          <Field label={t(isTrial ? "tools:recovery.start.toTrial" : "tools:recovery.start.to")} className="min-w-0 flex-1"><Input value={place} data-testid="recovery-target" spellCheck={false} className="font-mono" placeholder={isTrial ? "D:\\Restore test" : "K:\\"} onChange={(e) => { setPlace(e.target.value); setRefused(""); }} /></Field>
          <Button className="h-[2.125rem] phone:h-10" onClick={() => void pickFolder(place).then((path) => { if (path) setPlace(path); })}>{t("folders:browse")}</Button>
        </div>
        {isTrial && place && folder && <Note className="break-all">{t("tools:recovery.start.makes", { target })}</Note>}
        <Facts rows={[
          [t("tools:recovery.start.fromKopia"), data ? `${t("files:count", { count: files, shown: format.count(files) })} · ${format.size(data.sums.kopia[1])}` : "…"],
          ...(!isTrial && data?.sums.backblaze[0] ? [[t("tools:recovery.start.later"), format.size(data.sums.backblaze[1])] as const] : []),
          ...(free !== null ? [[t("tools:recovery.start.free"), format.size(free)] as const] : []),
        ]} />
        {needs !== null && free !== null && needs > free && <Callout data-testid="recovery-tight">{t("tools:recovery.start.tight", { needs: format.size(needs) })}</Callout>}
        <Note>{t("tools:recovery.start.keeps")}</Note>
        {refused && <Callout danger role="alert">{refused}</Callout>}
      </div>
    </Panel>
  );
}

/** Where everything goes, before anything is restored. */
export const showStart = (wanted: Wanted): void => showPanel((close) => <StartPlan {...wanted} onClose={close} />);
