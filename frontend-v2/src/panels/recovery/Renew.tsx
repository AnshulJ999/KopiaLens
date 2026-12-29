import { useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { appQuery } from "@/data/app";
import { endRenewing, recoveryQuery, renewPassword } from "@/data/recovery";
import { Button } from "@/ui/Button";
import { ask } from "@/ui/confirm/confirm";
import { notify, notifyFailure, notifyWarning } from "@/ui/notice";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Pill } from "@/ui/panel/parts";
import { Callout, Check, Field, Input } from "@/ui/parts";

interface Typed { current?: string; next?: string; again?: string }
type Went = "busy" | "done" | { error: string };
const ALL = "all";

const Later = () => {
  const { t } = useTranslation("recovery");
  return <Button onClick={useClosePanel()}>{t("renew.later")}</Button>;
};

/** New passwords after a key got into wrong hands: one for each repository, or the same for all. What is away now stays for later. */
function Renew({ ticket, onClose }: { ticket: string; onClose: () => void }) {
  const { t } = useTranslation("recovery");
  const { data: recovery } = useQuery(recoveryQuery);
  const { data: repos = [] } = useQuery({ ...appQuery, select: (s) => s.repos });
  // Those of the beginning: one that is done stays in the list
  const [first, setFirst] = useState<readonly string[] | null>(null);
  if (!first && recovery) setFirst(recovery.renewing);
  const ids = first ?? [];
  const [same, setSame] = useState(false);
  const [password, setPassword] = useState("");
  const [typed, setTyped] = useState<Readonly<Record<string, Typed>>>({});
  const [went, setWent] = useState<Readonly<Record<string, Went>>>({});
  const nameOf = (id: string) => repos.find((r) => r.id === id)?.name ?? id;
  const byRepo = recovery?.asks_for === "repositories";
  const left = ids.filter((id) => went[id] !== "done");
  const go = useMutation({
    mutationFn: async () => {
      const wanted = left.filter((id) => same || typed[id]?.next);
      if (!wanted.length) throw new Error(t("renew.missing", { name: nameOf(left[0] ?? "") }));
      const plan = wanted.map((id) => {
        const { next = "", again = "" } = typed[same ? ALL : id] ?? {};
        const name = same ? wanted.map(nameOf).join(", ") : nameOf(id);
        if (!next.trim()) throw new Error(t("renew.missing", { name }));
        if (next !== again) throw new Error(t("renew.differ", { name }));
        return { repo: id, new: next, ...(ticket ? { ticket } : { password }), ...(typed[id]?.current && { current: typed[id].current }) };
      });
      const apps = new Set<string>();
      let failed = 0;
      // One after the other, so that whatever goes wrong is said beside the repository it went wrong for
      for (const one of plan) {
        setWent((all) => ({ ...all, [one.repo]: "busy" }));
        const result = await renewPassword(one).then((a): Went => { a.ask_again.forEach((x) => apps.add(x)); return "done"; }, (e: Error): Went => ({ error: e.message }));
        if (result !== "done") failed++;
        setWent((all) => ({ ...all, [one.repo]: result }));
      }
      if (apps.size) notifyWarning(t("renew.apps", { apps: [...apps].join(", ") }));
      if (!failed && plan.length === left.length) { notify(t("renew.finished")); onClose(); }
    },
  });
  const set = (id: string, change: Typed) => setTyped((all) => ({ ...all, [id]: { ...all[id], ...change } }));
  const pair = (id: string, label: string) => (
    <div className="grid gap-2 sm:grid-cols-2">
      <Field label={label}><Input type="password" value={typed[id]?.next ?? ""} data-testid={`renew-${id}`} onChange={(e) => set(id, { next: e.target.value })} /></Field>
      <Field label={t("renew.again")}><Input type="password" value={typed[id]?.again ?? ""} data-testid={`renew-again-${id}`} onChange={(e) => set(id, { again: e.target.value })} /></Field>
    </div>
  );
  const count = same ? left.length : left.filter((id) => typed[id]?.next).length;
  return (
    <Panel id="recovery-renew" size="medium" title={t("renew.title")} onClose={onClose} mayClose={(aside) => !aside && !go.isPending}
      footer={{ end: <><Later /><Button look="primary" type="submit" form="recovery-renew" data-testid="renew-go" disabled={go.isPending || !left.length}>{go.isPending ? t("renew.working") : t("renew.go", { count: count || left.length })}</Button></> }}>
      <form id="recovery-renew" className="space-y-3 p-4" onSubmit={(e) => { e.preventDefault(); if (!go.isPending) go.mutate(); }}>
        <Callout><p>{t("renew.before")}</p><p>{t("renew.copied")}</p></Callout>
        {!ticket && recovery && !byRepo && <Field label={t(recovery.asks_for === "account" ? "form.account" : "form.encryption")}><Input type="password" value={password} autoComplete="current-password" onChange={(e) => setPassword(e.target.value)} /></Field>}
        {left.length > 1 && <Check checked={same} data-testid="renew-same" onChange={(e) => setSame(e.target.checked)}>{t("renew.same")}</Check>}
        {same && pair(ALL, t("renew.all"))}
        <ul className="divide-y divide-bd-soft rounded-md border border-bd">
          {ids.map((id) => {
            const now = went[id];
            const error = typeof now === "object" ? now.error : "";
            return (
              <li key={id} className="space-y-2 px-3 py-2.5">
                <div className="flex items-center gap-2"><span className="min-w-0 flex-1 truncate font-medium" translate="no">{nameOf(id)}</span>
                  <Pill tone={now === "done" ? "ok" : error ? "danger" : now === "busy" ? "warn" : undefined}>{t(now === "done" ? "renew.done" : now === "busy" ? "renew.busy" : "renew.left")}</Pill></div>
                {now !== "done" && byRepo && <Field label={t("renew.current")}><Input type="password" value={typed[id]?.current ?? ""} onChange={(e) => set(id, { current: e.target.value })} /></Field>}
                {now !== "done" && !same && pair(id, t("renew.new"))}
                {error && <p role="alert" className="text-xs break-words text-danger">{error}</p>}
              </li>
            );
          })}
        </ul>
        {go.error && <p role="alert" className="text-xs break-words text-danger">{go.error.message}</p>}
      </form>
    </Panel>
  );
}

/** `ticket`: proof that KopiaLens's password was typed just before. */
export const showRenew = (ticket = ""): void => showPanel((close) => <Renew ticket={ticket} onClose={close} />);

export async function stopRenewing(t: ReturnType<typeof useTranslation<"recovery">>["t"]): Promise<void> {
  if (await ask({ title: t("renew.stop.title"), body: t("renew.stop.body"), confirm: t("renew.stop.go"), danger: true })) await endRenewing().catch(notifyFailure);
}
