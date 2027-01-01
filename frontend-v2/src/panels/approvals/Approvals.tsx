import { useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api, ApiError } from "@/api/client";
import type { Answer } from "@/api/schema";
import { appKey } from "@/data/areas";
import { queryClient } from "@/data/client";
import { engineQuery } from "@/data/engine";
import * as format from "@/format/format";
import { useNow } from "@/look/now";
import { Banner } from "@/ui/Banner";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { notify, notifyFailure } from "@/ui/notice";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { List, ListRow, Section } from "@/ui/panel/parts";
import { Facts, Field, Input, Note } from "@/ui/parts";

type All = Answer<"/api/approvals", "get">;
export type Approval = All["approvals"][number];
export const approvalsQuery = { queryKey: appKey("approvals"), queryFn: ({ signal }: { signal: AbortSignal }) => api.get("/api/approvals", { signal }) };
const STATES = ["waiting", "approved", "used", "denied", "expired"] as const;

export const minutesLeft = (a: Approval, now: number): number => Math.max(0, Math.round((a.expires * 1000 - now) / 60_000));

function decide(a: Approval, yes: boolean, password: string | null): Promise<void> {
  return api.post(`/api/approvals/{approval_id}/${yes ? "approve" : "deny"}` as "/api/approvals/{approval_id}/approve", { password } as never, { path: { approval_id: a.id } }).then((answer) => {
    queryClient.setQueryData(approvalsQuery.queryKey, answer);
    void queryClient.invalidateQueries({ queryKey: engineQuery.queryKey });
  });
}

const Cancel = () => { const { t } = useTranslation("common"); return <Button onClick={useClosePanel()}>{t("cancel")}</Button>; };

/** Everything about what a token asked to do, before saying yes. */
function Review({ approval: a, onClose }: { approval: Approval; onClose: () => void }) {
  const { t } = useTranslation("approvals");
  const now = useNow(30_000);
  const { data } = useQuery(approvalsQuery);
  const [password, setPassword] = useState("");
  const asks = !!a.needs_password && !!data?.has_account;
  const left = minutesLeft(a, now);
  const deletes = /^(Remove|Delete|Save policies, then)/.test(a.label);
  const sample = a.sample ?? [];
  const total = a.sample_total ?? sample.length;
  const go = useMutation({
    mutationFn: (yes: boolean) => { if (yes && asks && !password) throw new Error(t("needsPassword")); return decide(a, yes, yes && asks ? password : null); },
    onSuccess: (_, yes) => { notify(t(yes ? "approved" : "denied")); onClose(); },
    onError: (e) => { if (e instanceof ApiError && e.status !== 401) { notifyFailure(e); void queryClient.invalidateQueries({ queryKey: approvalsQuery.queryKey }); onClose(); } },
  });
  return (
    <Panel id="approval" size="question" title={t("review", { what: a.label })} onClose={onClose}
      footer={{ end: <><Cancel /><Button disabled={go.isPending} onClick={() => go.mutate(false)}>{t("deny")}</Button><Button look={deletes ? "danger" : "primary"} data-testid="approve" disabled={go.isPending || (asks && !password)} onClick={() => go.mutate(true)}>{t("approve")}</Button></> }}>
      <form className="space-y-3 p-4" onSubmit={(e) => { e.preventDefault(); if (!deletes) go.mutate(true); }}>
        {a.detail && <p>{a.detail}</p>}
        <Facts rows={[...(a.facts as [string, string][]), [t("askedBy"), t(a.token_mode ? "tokenLevel" : "token", { name: a.token_name, level: a.token_mode })], [t("asked"), format.moment(a.created)], [t("expires"), t("expiresIn", { count: left })]]} />
        {sample.length > 0 && <Section title={total > sample.length ? t("firstOf", { shown: sample.length, total: format.count(total) }) : t("allOf", { count: sample.length })}><List>{sample.map((s) => <ListRow key={s}><span translate="no" className="font-mono break-all">{s}</span></ListRow>)}</List></Section>}
        <details className="text-xs" data-testid="approval-request">
          <summary className="cursor-pointer text-muted">{t("request")}</summary>
          <pre translate="no" className="mt-1.5 max-h-48 overflow-auto rounded-md border border-bd bg-surface2 px-2.5 py-2 font-mono text-(length:--fs-xs) break-all whitespace-pre-wrap">{a.request}</pre>
        </details>
        {asks && <Field label={t("password")}><Input type="password" autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} /></Field>}
        {go.error && <p role="alert" className="text-xs text-danger">{go.error.message}</p>}
      </form>
    </Panel>
  );
}
export const reviewApproval = (approval: Approval): void => showPanel((close) => <Review approval={approval} onClose={close} />);

/** The newest thing an API token asks to do, on every page until it is answered. */
export function ApprovalBanner({ onShowAll }: { onShowAll: () => void }) {
  const { t } = useTranslation("approvals");
  const now = useNow(30_000);
  const { data } = useQuery(approvalsQuery);
  const waiting = (data?.approvals ?? []).filter((a) => a.status === "waiting");
  const [newest] = waiting;
  if (!newest) return null;
  // The first two facts, so the request is clear before it is opened.
  const facts = (newest.facts as [string, string][]).filter(([name]) => name !== "Repository").slice(0, 2).map((fact) => fact.join(": "));
  return (
    <Banner data-testid="approvals-waiting" title={t("asks", { name: newest.token_name, what: newest.label })} note={[...facts, t("left", { count: minutesLeft(newest, now) })].join(" · ")}>
      <Button onClick={() => reviewApproval(newest)}>{t("approveMore")}</Button>
      <Button look="quiet" onClick={() => void decide(newest, false, null).then(() => notify(t("denied")), notifyFailure)}>{t("deny")}</Button>
      {waiting.length > 1 && <Button look="quiet" onClick={onShowAll}>{t("more", { count: waiting.length - 1 })}</Button>}
    </Banner>
  );
}

/** What API tokens asked to do that waits for a yes, and what became of the rest. */
export function Approvals() {
  const { t } = useTranslation("approvals");
  const now = useNow(30_000);
  const { data } = useQuery(approvalsQuery);
  if (!data?.approvals.length) return null;
  const stateOf = (a: Approval) => {
    if (a.status === "waiting") return t("waitingSince", { when: format.moment(a.created), count: minutesLeft(a, now) });
    const known = STATES.find((s) => s === a.status);
    const name = known ? t(`states.${known}`) : a.status;
    return a.decided_by ? t("by", { state: name, who: a.decided_by }) : name;
  };
  return (
    <div className="space-y-1" data-testid="approvals">
      <h3 className="font-medium">{t("title")}</h3>
      {data.approvals.map((a) => (
        <div key={a.id} className={cn("flex flex-wrap items-center gap-3 rounded-md border px-3 py-2 text-xs", a.status === "waiting" ? "border-warn-bd bg-warn-bg" : "border-bd-soft")}>
          <div className="min-w-0 flex-1"><p className="font-medium">{a.label}</p>{a.detail && <p>{a.detail}</p>}<Note>{a.token_name} · {stateOf(a)}</Note></div>
          {a.status === "waiting" && <span className="flex gap-2"><Button onClick={() => reviewApproval(a)}>{t("approveMore")}</Button><Button look="quiet" onClick={() => void decide(a, false, null).then(() => notify(t("denied")), notifyFailure)}>{t("deny")}</Button></span>}
        </div>
      ))}
    </div>
  );
}
