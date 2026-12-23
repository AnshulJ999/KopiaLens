import { useQuery } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { runsHere } from "@/data/backups";
import { engineQuery } from "@/data/engine";
import { hostQuery } from "@/data/host";
import { jobQuery } from "@/data/jobs";
import { newSnapshotQuery, type PolicySummary } from "@/data/newSnapshot";
import { folderOf, sourcesQuery } from "@/data/owners";
import { useWhyOff } from "@/data/permissions";
import * as format from "@/format/format";
import { startJob } from "@/panels/job/job";
import { Counters } from "@/panels/job/Counters";
import { showPolicy } from "@/panels/policy/PolicyPanel";
import { Button } from "@/ui/Button";
import { LogView } from "@/ui/LogView";
import { notifyFailure } from "@/ui/notice";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Facts, Field, Input, Note } from "@/ui/parts";
import { pickFolder } from "@/ui/pickFolder";

const UNITS = [[86_400, "day"], [3600, "hour"], [60, "minute"], [1, "second"]] as const;

/** The policy a folder follows, in four lines. */
function usePolicyFacts() {
  const { t } = useTranslation("sources");
  const every = (seconds: number) => {
    const [span, unit] = UNITS.find(([s]) => seconds % s === 0) ?? UNITS[3];
    return t(`policy.every.${unit}`, { count: seconds / span });
  };
  return (p: PolicySummary): [string, string][] => {
    const when = [...(p.interval ? [every(p.interval)] : []), ...(p.times ?? []).map((time) => t("policy.at", { time })), ...(p.cron ?? [])].join(", ");
    const keeps = Object.entries(p.retention ?? {}).map(([kind, n]) => `${n} ${kind}`).join(", ");
    return [
      [t("policy.name"), p.own ? t("policy.own") : p.from === "global" ? t("policy.global") : t("policy.inherited", { folder: folderOf(p.from) })],
      [t("policy.schedule"), p.manual ? t("policy.manual") : when || t("policy.none")],
      [t("policy.keeps"), keeps || t("policy.everything")],
      [t("policy.rules"), format.count(p.rules)],
    ];
  };
}

/** kopia's own estimate, which reads the folder without backing anything up. */
function Estimate({ repo, path, before }: { repo: string; path: string; before: ReactNode }) {
  const { t } = useTranslation("sources");
  const [id, setId] = useState("");
  const { data: job } = useQuery({ ...jobQuery(id), enabled: id !== "" });
  const running = id !== "" && (!job || job.state === "running");
  const start = async () => {
    const { job_id } = await api.post("/api/jobs/start", { kind: "snapshot_estimate", repo, params: { path }, label: path }) as { job_id: string };
    setId(job_id);
  };
  const said = job?.lines.map((l) => l.slice(9)).filter((l) => /^(Snapshot (includes|excludes)|Encountered|Estimated upload time)/.test(l)) ?? [];
  return (
    <div className="space-y-1.5">
      <div className="flex flex-wrap items-center gap-2">
        {before}
        <Button disabled={running} data-testid="estimate" onClick={() => void start().catch(notifyFailure)}>{t(running ? "new.estimating" : "new.estimate")}</Button>
        {running && id && <Button look="quiet" onClick={() => void api.post("/api/jobs/stop", { job_id: id }).catch(notifyFailure)}>{t("new.stop")}</Button>}
        {running && job?.progress_text && <span className="min-w-0 flex-1 truncate text-xs text-muted">{job.progress_text}</span>}
      </div>
      {job && (
        <>
          <Counters of={job.counters} className="rounded-md border border-bd" />
          {said.map((line) => <p key={line} className="text-xs">{line}</p>)}
          {job.state === "failed" && <p className="text-xs text-danger">{t("new.estimateFailed")}</p>}
          <details className="text-xs"><summary className="cursor-pointer text-muted">{t("new.details")}</summary><LogView lines={job.lines} empty="" className="mt-1 max-h-48" /></details>
        </>
      )}
    </div>
  );
}

function Start({ repo, source, path, description }: { repo: string; source: string; path: string; description: string }) {
  const { t } = useTranslation(["sources", "common"]);
  const close = useClosePanel();
  const off = useWhyOff(repo, "non_destructive");
  const [busy, setBusy] = useState(false);
  const start = async () => {
    setBusy(true);
    const id = await startJob("snapshot_create", repo, { source, description }, path);
    setBusy(false);
    if (id) close();
  };
  return (
    <>
      {off && <Note className="text-warn">{off}</Note>}
      <Button onClick={close}>{t("common:cancel")}</Button>
      <Button look="primary" data-testid="new-snapshot-start" disabled={!source || busy || off !== null} onClick={() => void start()}>{t("new.start")}</Button>
    </>
  );
}

/** Backs up any folder or file of this computer, now. */
export function NewSnapshot({ repo, onClose }: { repo: string; onClose: () => void }) {
  const { t } = useTranslation(["sources", "folders"]);
  const [typed, setTyped] = useState("");
  const [path, setPath] = useState("");
  const [description, setDescription] = useState("");
  const { data, error, isFetching } = useQuery(newSnapshotQuery(repo, path));
  const { data: host } = useQuery(hostQuery);
  const { data: sources = [] } = useQuery(sourcesQuery(repo));
  const { data: engine } = useQuery({ ...engineQuery, select: (s) => s.repos.find((r) => r.repo === repo) });
  const policyFacts = usePolicyFacts();
  const check = data?.ok && typed.trim() === path ? data : null;
  const problem = error?.message ?? (data && !data.ok ? data.error : "");
  const look = (next: string) => { setTyped(next); setPath(next.trim()); };
  return (
    <Panel id="new-snapshot" size="medium" title={t("new.title")} help={t("new.help")} docs="new-snapshot" onClose={onClose} footer={{
      start: check && runsHere(engine) && <Note className="phone:hidden">{t("new.later")}</Note>,
      end: <Start repo={repo} source={check?.source ?? ""} path={check?.path ?? ""} description={description} />,
    }}>
      <div className="space-y-3 p-4">
        <form className="flex items-end gap-2" onSubmit={(e) => { e.preventDefault(); look(typed); }}>
          <Field label={t("new.path")} className="flex-1">
            <Input value={typed} onChange={(e) => setTyped(e.target.value)} onBlur={() => look(typed)} list="new-snapshot-paths" data-testid="new-snapshot-path"
              placeholder={t(host?.os === "windows" ? "new.hintWindows" : "new.hint")} spellCheck={false} className="font-mono" />
          </Field>
          <Button className="h-[2.125rem] font-medium phone:h-10" onClick={() => void pickFolder(typed).then((chosen) => { if (chosen) look(chosen); })}>{t("folders:browse")}</Button>
          <datalist id="new-snapshot-paths">{sources.map((s) => <option key={s} value={folderOf(s)}>{folderOf(s)}</option>)}</datalist>
        </form>
        {isFetching && !data && <Note>{t("new.checking")}</Note>}
        {problem && <p role="alert" className="text-xs text-danger">{problem}</p>}
        {check && (
          <>
            <Facts rows={[
              [t("new.source"), <span key="source" translate="no" className="font-mono">{check.source}</span>],
              [t("new.soFar"), check.snapshots ? t("new.count", { count: check.snapshots }) : t("new.first")],
              ...policyFacts(check.policy),
            ]} />
            <Estimate key={check.path} repo={repo} path={check.path} before={<Button data-testid="new-snapshot-policy" onClick={() => showPolicy(repo, check.source, { create: true })}>{t(check.policy.own ? "policy.edit" : "policy.giveOwn")}</Button>} />
            <Field label={t("new.description")}><Input value={description} onChange={(e) => setDescription(e.target.value)} placeholder={t("new.descriptionHint")} /></Field>
          </>
        )}
      </div>
    </Panel>
  );
}
