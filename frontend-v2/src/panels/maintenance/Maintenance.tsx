import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useMaintenanceNow } from "@/actions/maintenanceNow";
import { appQuery } from "@/data/app";
import { engineQuery } from "@/data/engine";
import { useWhyOff } from "@/data/permissions";
import { statsQuery } from "@/data/stats";
import * as format from "@/format/format";
import { startJob } from "@/panels/job/job";
import { Button } from "@/ui/Button";
import { ask } from "@/ui/confirm/confirm";
import { useNow } from "@/look/now";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Callout, Facts, Named, Note, Segments } from "@/ui/parts";

type Kind = "quick" | "full";
/** kopia's own names: "full" waits before it deletes unused data, "none" doesn't. */
type Safety = "full" | "none";
type Fact = readonly [name: string, value: string];

const APPS = ["kopiaui", "blinkdisk"] as const;

/** What "none" can do to a backup, and what keeps that from happening here: that depends on who makes the backups. */
function useWarning(repo: string): string {
  const { t } = useTranslation(["maintenance", "backups"]);
  const { data: engine } = useQuery({ ...engineQuery, select: (s) => s.repos.find((r) => r.repo === repo) });
  if (engine?.choice === "kopialens") return t("maintenance:none.here");
  const app = APPS.find((a) => a === engine?.engine);
  return app ? t("maintenance:none.app", { app: t(`backups:app.${app}`) }) : t("maintenance:none.elsewhere");
}

function useMaintenance(repo: string, kind: Kind, safety: Safety) {
  const { t } = useTranslation("maintenance");
  const { data: name = repo } = useQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo)?.name });
  const { data, error } = useQuery(statsQuery(repo));
  const { maintenance: info, capacity, available } = data?.parsed ?? {};
  const now = useNow(60_000);
  const when = (time: string) => format.time(time, true).shown;
  const at = info?.next_full ? format.toDate(info.next_full).getTime() : 0;
  const next = info?.full_enabled === false ? t("facts.off") : at <= 0 || !info?.next_full ? null : at > now ? when(info.next_full) : t("facts.due");
  const facts: Fact[] = [
    [t("facts.repository"), name], [t("facts.type"), t(`type.${kind}`)], [t("facts.safety"), t(`safety.${safety}`)], [t("facts.owner"), info?.owner || t("facts.unknown")],
    ...(info?.last_quick ? [[t("facts.lastQuick"), when(info.last_quick)] as const] : []),
    ...(info?.last_full ? [[t("facts.lastFull"), when(info.last_full)] as const] : []),
    ...(info?.last_run && !info.last_quick && !info.last_full ? [[t("facts.lastRun"), when(info.last_run)] as const] : []),
    ...(capacity ? [[t("facts.disk"), t("facts.free", { free: format.size(available ?? 0), all: format.size(capacity) })] as const] : []),
  ];
  return { name, facts, next, owner: info?.owner_match === false ? info.owner || "?" : null, loading: !data && !error, error };
}

function Buttons({ repo, kind, safety, facts, off }: { repo: string; kind: Kind; safety: Safety; facts: readonly Fact[]; off: boolean }) {
  const { t } = useTranslation(["maintenance", "common"]);
  const close = useClosePanel();
  const why = useWhyOff(repo, "non_destructive");
  const warning = useWarning(repo);
  const none = safety === "none";
  const run = async () => {
    const yes = await ask({
      title: t(`maintenance:ask.${kind}`), facts, confirm: t(`maintenance:run.${kind}`), danger: none, ...(none && { callout: warning }), ...(kind === "full" && { note: t("maintenance:long") }),
    });
    if (yes && await startJob("maintenance", repo, { full: kind === "full", safety }, t(none ? `maintenance:jobNone.${kind}` : `maintenance:job.${kind}`))) close();
  };
  return (
    <>
      {why && <Note className="text-warn">{why}</Note>}
      <Button onClick={close}>{t("common:cancel")}</Button>
      <Button look={none ? "danger" : "primary"} data-testid="maintenance-run" disabled={off || why !== null} onClick={() => void run()}>{t(`maintenance:run.${kind}`)}…</Button>
    </>
  );
}

function Maintenance({ repo, onClose }: { repo: string; onClose: () => void }) {
  const { t } = useTranslation("maintenance");
  const [kind, setKind] = useState<Kind>("full");
  const [safety, setSafety] = useState<Safety>("full");
  const { name, facts, next, owner, loading, error } = useMaintenance(repo, kind, safety);
  const warning = useWarning(repo);
  const now = useMaintenanceNow(repo);
  return (
    <Panel id="maintenance" size="question" title={t("title")} help={t("help")} docs="maintenance" subtitle={name} onClose={onClose} footer={{ end: <Buttons repo={repo} kind={kind} safety={safety} facts={facts} off={loading || owner !== null} /> }}>
      <div className="space-y-4 p-4">
        <div className="flex flex-wrap items-center gap-4">
          <Named label={t("facts.type")}><Segments label={t("facts.type")} data-testid="maintenance-type" value={kind} onChoose={setKind} choices={[{ id: "quick", label: t("type.quick"), tip: t("type.quickTip") }, { id: "full", label: t("type.full"), tip: t("type.fullTip") }]} /></Named>
          <Named label={t("facts.safety")}><Segments label={t("facts.safety")} data-testid="maintenance-safety" value={safety} onChoose={setSafety} choices={[{ id: "full", label: t("safety.full"), tip: t("safety.fullTip") }, { id: "none", label: t("safety.none"), tip: t("safety.noneTip") }]} /></Named>
        </div>
        {loading && <Note>{t("reading")}</Note>}
        {error && <Callout role="alert">{error.message}</Callout>}
        {now && <Callout data-testid="maintenance-now">{now}</Callout>}
        {owner !== null && <Callout>{t("notOwner", { owner })}</Callout>}
        {safety === "none" && <Callout>{warning}</Callout>}
        {!loading && !error && <Facts rows={[...facts, ...(next ? [[t("facts.nextFull"), next] as const] : [])]} />}
        <Note>{t("runs")}</Note>
      </div>
    </Panel>
  );
}

/** Runs kopia's maintenance, which gives back the space that deletes left behind. */
export const showMaintenance = (repo: string): void => showPanel((close) => <Maintenance repo={repo} onClose={close} />);
