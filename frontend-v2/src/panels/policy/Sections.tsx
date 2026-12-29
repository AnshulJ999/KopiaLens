import { useMutation, useQueryClient } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { inDesktopApp } from "@/boot";
import { appQuery } from "@/data/app";
import { engineQuery } from "@/data/engine";
import { EVERY_SOURCE } from "@/data/owners";
import { fieldsQuery } from "@/data/policies";
import { isRetention, triedOf } from "@/data/retention";
import { useWhyOff } from "@/data/permissions";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { showWhoRuns } from "@/panels/repository/WhoRuns";
import { simulateSource } from "@/screens/snapshots/place";
import { Button } from "@/ui/Button";
import { ask } from "@/ui/confirm/confirm";
import { notify, notifyFailure, notifyWarning } from "@/ui/notice";
import { closePanels } from "@/ui/panel/open";
import { Section as Part } from "@/ui/panel/parts";
import { Callout, Note } from "@/ui/parts";
import type { Section } from "./drafts";
import { Effect } from "./Effect";
import { Fields } from "./FieldRows";
import { Rules } from "./Rules";
import type { Editing } from "./useEditing";
import { valueAt } from "./values";

const NEXT_SHOWN = 5;

/** What a changed retention does, and the way to try it on the snapshots themselves. */
function Retention({ e }: { e: Editing }) {
  const { t } = useTranslation("policy");
  const changes = Object.fromEntries(Object.entries(e.draft.fields).filter(([path]) => isRetention(path)));
  const isSource = !!e.row;
  const tryIt = () => {
    closePanels();
    simulateSource(e.repo, isSource ? e.target : EVERY_SOURCE, triedOf(changes));
  };
  return (
    <div className="space-y-3">
      <Fields e={e} fields={e.fieldsOf("retention")} />
      {Object.keys(changes).length > 0 && <Part title={t("impact.title")}><Effect repo={e.repo} writes={[{ target: e.target, fields: changes }]} /><Note>{t("impact.note")}</Note></Part>}
      <Button data-testid="policy-simulate" onClick={tryIt}>{t(isSource ? "impact.try" : "impact.tryAll")}</Button>
    </div>
  );
}

/** Who runs the schedules of a repository, in a sentence. */
function useRunner(repo: string): string {
  const { t } = useTranslation(["policy", "backups"]);
  const { data: engine } = useTabQuery({ ...engineQuery, select: (s) => s.repos.find((r) => r.repo === repo) });
  if (!engine) return t("runner.unknown");
  if (engine.choice === "kopialens") return t(engine.state === "paused" ? "runner.paused" : "runner.here");
  if (engine.engine === "none") return t("runner.nobody");
  const app = (["kopiaui", "blinkdisk", "kopia", "kopialens"] as const).find((a) => a === engine.engine);
  return t("runner.app", { app: app ? t(`backups:app.${app}`) : engine.engine });
}

function Schedule({ e }: { e: Editing }) {
  const { t } = useTranslation(["policy", "backups"]);
  const runner = useRunner(e.repo);
  const { resolved } = e;
  const manual = !!valueAt(resolved?.effective, "scheduling.manual");
  const next = manual ? [] : resolved?.next_snapshots.slice(0, NEXT_SHOWN) ?? [];
  return (
    <div className="space-y-3">
      <Fields e={e} fields={e.fieldsOf("schedule")} />
      <Part title={t("next.title")}>
        {next.length > 0 ? <ul className="space-y-0.5 text-xs">{next.map((time) => <li key={time}><span className="tabular-nums">{format.moment(time)}</span> <span className="text-muted">({format.ago(time)})</span></li>)}</ul>
          : resolved && <p className="text-xs">{t(manual ? "next.manual" : "next.none")}</p>}
        <Note>{runner} <button type="button" className="tap underline hover:text-fg" onClick={() => showWhoRuns(e.repo)}>{t("backups:whoRuns")}</button></Note>
      </Part>
    </div>
  );
}

/** Scripts run only where the connection file allows it. The desktop app can change that for its own computer, a server when whoever starts it allows it. */
function ScriptsSwitch({ e }: { e: Editing }) {
  const { t } = useTranslation("policy");
  const client = useQueryClient();
  const off = useWhyOff(e.repo, "non_destructive");
  const { data: repoName } = useTabQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === e.repo)?.name });
  const { user, host, enable_actions: isOn, server_allows_scripts: serverAllows } = e.meta?.client ?? {};
  const change = useMutation({
    mutationFn: (enable: boolean) => api.post("/api/client/scripts", { repo: e.repo, enable }) as Promise<{ restart_apps?: string[] }>,
    onSuccess: ({ restart_apps: apps = [] }, enable) => {
      void client.invalidateQueries({ queryKey: fieldsQuery(e.repo).queryKey });
      const done = t(enable ? "scripts.turnedOn" : "scripts.turnedOff");
      if (apps.length) notifyWarning(`${done} ${t("scripts.restart", { apps: apps.join(", ") })}`); else notify(done);
    },
    onError: notifyFailure,
  });
  if (!host) return null;
  const turn = async (enable: boolean) => {
    const yes = await ask({
      title: t(enable ? "scripts.askOn" : "scripts.askOff"), facts: [[t("scripts.repository"), repoName ?? e.repo], [t("scripts.computer"), user ? `${user}@${host}` : t("scripts.thisOne")]],
      note: t(enable ? "scripts.noteOn" : "scripts.noteOff"), confirm: t(enable ? "scripts.on" : "scripts.off"),
    });
    if (yes) change.mutate(enable);
  };
  const hasSwitch = serverAllows === undefined ? inDesktopApp : serverAllows || isOn;
  const button = hasSwitch && <Button look="quiet" data-testid="scripts-switch" disabled={off !== null || change.isPending} title={off ?? undefined} onClick={() => void turn(!isOn)}>{t(isOn ? "scripts.off" : "scripts.on")}</Button>;
  if (isOn) return button && <Note className="mb-2 flex items-center gap-2"><span className="flex-1">{t("scripts.areOn")}</span>{button}</Note>;
  return <Callout className="mb-2 flex items-center gap-2"><span className="flex-1">{t("scripts.areOff")}{serverAllows === false && ` ${t("scripts.askServer")}`}</span>{button}</Callout>;
}

const Group = ({ title, open, children }: { title: string; open?: boolean; children: ReactNode }) => (
  <details open={open} className="border-t border-bd-soft pt-0.5 first:border-t-0"><summary className="cursor-pointer py-1.5 text-sm font-medium select-none">{title}</summary>{children}</details>
);

function Advanced({ e }: { e: Editing }) {
  const { t } = useTranslation("policy");
  const groups = [...new Set(e.fieldsOf("advanced").map((f) => f.group ?? ""))];
  // The server names the groups.
  const said: Record<string, ReactNode> = {
    "Snapshot scripts": <ScriptsSwitch e={e} />, "Splitter": <Callout className="mb-2">{t("group.splitter")}</Callout>, "Logging": <Note className="mb-2">{t("group.logging")}</Note>, "Inheritance": <Callout className="mb-2">{t("group.inheritance")}</Callout>,
  };
  return (
    <div className="space-y-2">
      {groups.map((group) => <Group key={group} title={group} open={group === "Error handling"}>{said[group]}<Fields e={e} fields={e.fieldsOf("advanced", group)} /></Group>)}
      {e.resolved && <Group title={t("raw")}><pre translate="no" className="max-h-72 overflow-auto rounded-md bg-surface2 p-2 font-mono text-(length:--fs-xs) whitespace-pre-wrap">{JSON.stringify(e.resolved.draft, null, 2)}</pre></Group>}
    </div>
  );
}

/** One part of a policy. */
export function SectionBody({ section, e }: { section: Section; e: Editing }) {
  const { t } = useTranslation("policy");
  switch (section) {
    case "exclusions": return <Rules e={e} />;
    case "schedule": return <Schedule e={e} />;
    case "advanced": return <Advanced e={e} />;
    case "files": return <Fields e={e} fields={e.fieldsOf("files")} />;
    case "compression": return <><Note className="mb-2">{t("compressionNote")}</Note><Fields e={e} fields={e.fieldsOf("compression")} /></>;
    case "retention": return <Retention e={e} />;
  }
}
