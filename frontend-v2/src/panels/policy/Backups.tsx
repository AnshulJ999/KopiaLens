import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { queryClient } from "@/data/client";
import { isHeld, newDataWaits } from "@/data/held";
import { backupQuery, backupsQuery, restoreCommandQuery } from "@/data/policies";
import { useWhyOff } from "@/data/permissions";
import { markStale } from "@/data/stale";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { usePolicyName } from "@/panels/exclude/names";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { copyText } from "@/ui/copy";
import { notify, notifyFailure } from "@/ui/notice";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { List, ListRow, Pill } from "@/ui/panel/parts";
import { Callout, Named, Note, Segments } from "@/ui/parts";

type Mode = "merge" | "mirror";
const FEW = 3;

const CELL = "px-2.5 py-1.25";

function RestoreButtons({ repo, name, mode, count, command, onFailed }: { repo: string; name: string; mode: Mode; count: number | null; command: string; /** `said`: kopia's own words. */ onFailed: (said: string | null) => void }) {
  const { t } = useTranslation(["policy", "common"]);
  const close = useClosePanel();
  const off = useWhyOff(repo, "non_destructive");
  const restore = useMutation({
    mutationFn: () => api.post("/api/policies/restore", { repo, name, mode, confirmed: true }),
    onMutate: () => onFailed(null),
    onSuccess: ({ ok, output_tail: said }) => {
      if (!ok) return onFailed(said);
      notify(t("restore.done", { name }));
      if (markStale(queryClient, { type: "policies-changed", repo }, isHeld())) newDataWaits();
      close();
    },
    onError: notifyFailure,
  });
  const mirror = mode === "mirror";
  const go = async () => {
    const yes = await ask({
      title: t("restore.ask"), facts: [[t("restore.backup"), name], [t("restore.modeFact"), t(mirror ? "restore.mirrorFact" : "restore.mergeFact")], [t("restore.policies"), count === null ? "?" : t("restore.inBackup", { count })]],
      ...(mirror && { callout: t("restore.mirrorWarning") }), note: t("restore.note"), ...(command && { command }), confirm: t(mirror ? "restore.mirrorGo" : "restore.mergeGo"), danger: mirror,
    });
    if (yes) restore.mutate();
  };
  return (
    <>
      {off && <Note className="text-warn">{off}</Note>}
      <Button onClick={close}>{t("common:cancel")}</Button>
      {command && <Button look="quiet" onClick={() => copyText(command)}>{t("common:copyCommand")}</Button>}
      <Button look={mirror ? "danger" : "primary"} data-testid="policy-restore" disabled={!command || restore.isPending || off !== null} onClick={() => void go()}>{t(mirror ? "restore.mirrorGo" : "restore.mergeGo")}…</Button>
    </>
  );
}

function RestoreReview({ repo, name, onClose }: { repo: string; name: string; onClose: () => void }) {
  const { t } = useTranslation("policy");
  const policyName = usePolicyName(repo);
  const [mode, setMode] = useState<Mode>("merge");
  const [failed, setFailed] = useState<string | null>(null);
  const { data: policies, error, isPending } = useTabQuery(backupQuery(repo, name));
  const command = useTabQuery(restoreCommandQuery(repo, name, mode));
  const problem = error ?? command.error;
  return (
    <Panel id="policy-restore" size="large" title={t("restore.title")} subtitle={<span translate="no" className="font-mono">{name}</span>} onClose={onClose}
      footer={{ start: <Note className="phone:hidden">{t("restore.first")}</Note>, end: <RestoreButtons repo={repo} name={name} mode={mode} count={policies?.length ?? null} command={command.data?.command ?? ""} onFailed={setFailed} /> }}>
      <div className="space-y-3 p-4">
        <Note>{t("restore.own")}</Note>
        {isPending && <Note aria-live="polite">{t("restore.reading")}</Note>}
        {problem && <Callout role="alert">{problem.message}</Callout>}
        {failed !== null && (
          <Callout danger role="alert" data-testid="restore-failed">
            {t("restore.failed")}
            {failed.trim() && <details className="mt-1"><summary className="cursor-pointer">{t("restore.details")}</summary><pre translate="no" className="mt-1 max-h-48 overflow-auto font-mono text-(length:--fs-xs) break-all whitespace-pre-wrap">{failed.trim()}</pre></details>}
          </Callout>
        )}
        {policies && (
          <List whole>
            {policies.map(({ target, rules }) => (
              <ListRow key={target} className="items-baseline">
                <span translate="no" className="w-2/5 shrink-0 break-all">{policyName(target)}</span>
                <span className="min-w-0 flex-1 break-words text-muted">{rules.length ? t("restore.rules", { rules: t("rules.count", { count: rules.length }), some: rules.slice(0, FEW).join(", ") }) : t("restore.noRules")}</span>
              </ListRow>
            ))}
          </List>
        )}
        {policies === null && <Note>{t("restore.unreadable")}</Note>}
        <Named label={t("restore.mode")}>
          <Segments label={t("restore.mode")} value={mode} onChoose={setMode} choices={[{ id: "merge", label: t("restore.merge") }, { id: "mirror", label: t("restore.mirror") }]} />
          <Note className="mt-1">{t(mode === "mirror" ? "restore.mirrorNote" : "restore.mergeNote")}</Note>
        </Named>
      </div>
    </Panel>
  );
}

function BackupsButtons({ repo }: { repo: string }) {
  const { t } = useTranslation(["policy", "common"]);
  const client = useQueryClient();
  const now = useMutation({
    mutationFn: () => api.post("/api/policies/backup", { repo }),
    onSuccess: ({ name }) => { notify(t("backups.written", { name })); void client.invalidateQueries({ queryKey: backupsQuery(repo).queryKey }); },
    onError: notifyFailure,
  });
  return <><Button data-testid="policy-backup-now" disabled={now.isPending} onClick={() => now.mutate()}>{t("backups.now")}</Button><Button onClick={useClosePanel()}>{t("common:close")}</Button></>;
}

function Backups({ repo, onClose }: { repo: string; onClose: () => void }) {
  const { t } = useTranslation("policy");
  const { data, error } = useTabQuery(backupsQuery(repo));
  const triggers = { "pre-write": t("backups.preWrite"), "pre-restore": t("backups.preRestore"), nightly: t("backups.nightly"), manual: t("backups.manual") };
  return (
    <Panel id="policy-backups" size="large" title={t("backups.title")} subtitle={t("backups.when")} onClose={onClose} footer={{ start: <Note className="phone:hidden">{t("backups.where")}</Note>, end: <BackupsButtons repo={repo} /> }}>
      <div className="p-4">
        {error ? <Callout role="alert">{error.message}</Callout> : !data ? <Note>{t("loading")}</Note> : !data.length ? <Note>{t("backups.none")}</Note> : (
          <div className="overflow-hidden rounded-md border border-bd">
            <table className="w-full text-left text-xs">
              <thead className="bg-surface2"><tr>
                <th className={CELL}>{t("backups.columns.when")}</th><th className={CELL}>{t("backups.columns.trigger")}</th><th className={cn(CELL, "text-right")}>{t("backups.columns.size")}</th><th className={cn(CELL, "phone:hidden")}>{t("backups.columns.file")}</th><th aria-label={t("backups.review")} />
              </tr></thead>
              <tbody>
                {data.map((b) => (
                  <tr key={b.name} className="border-t border-bd-soft" title={b.name}>
                    <td className={cn(CELL, "whitespace-nowrap")}>{format.time(b.ts).shown}</td><td className={CELL}><Pill>{triggers[b.trigger]}</Pill></td><td className={cn(CELL, "text-right whitespace-nowrap tabular-nums")}>{format.size(b.size)}</td>
                    <td translate="no" className={cn(CELL, "font-mono break-all phone:hidden")}>{b.name}</td>
                    <td className={cn(CELL, "text-right")}><Button look="quiet" className="h-5.5" onClick={() => showPanel((close) => <RestoreReview repo={repo} name={b.name} onClose={close} />)}>{t("backups.review")}</Button></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </Panel>
  );
}

/** Copies of every policy, taken before each change. */
export const showPolicyBackups = (repo: string): void => showPanel((close) => <Backups repo={repo} onClose={close} />);
