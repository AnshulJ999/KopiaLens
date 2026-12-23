import { useMutation, useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { queryClient } from "@/data/client";
import { licenceQuery } from "@/data/permissions";
import * as format from "@/format/format";
import { Button } from "@/ui/Button";
import { ask } from "@/ui/confirm/confirm";
import { notify } from "@/ui/notice";
import { Pill } from "@/ui/panel/parts";
import { Bar, Callout, Field, Input, Note } from "@/ui/parts";
import { SetButton } from "../controls";

type Full = Answer<"/api/licence", "get">;
type Other = NonNullable<Full["others"]>[number];
const STATES = ["none", "active", "expired", "invalid", "banned", "not_covered"] as const;
type State = (typeof STATES)[number];
const stateOf = (state: string | undefined): State => STATES.find((s) => s === state) ?? "none";
const take = (answer: unknown) => queryClient.setQueryData(licenceQuery.queryKey, answer as never);
const WAIT = 2500;
const PATIENCE = 10 * 60_000;

/** Signing in with Patreon happens in the browser; this asks until it is done. */
function usePatreon(onError: (message: string) => void) {
  const { t } = useTranslation("licence");
  const [waiting, setWaiting] = useState(false);
  const on = useRef(false);
  useEffect(() => () => { on.current = false; }, []);
  const stop = () => { on.current = false; setWaiting(false); };
  const start = async () => {
    try {
      const { url, session } = await api.post("/api/licence/patreon/start") as { url: string; session: string };
      window.open(url, "_blank", "noopener");
      on.current = true;
      setWaiting(true);
      const until = Date.now() + PATIENCE;
      while (on.current && Date.now() < until) {
        await new Promise((done) => setTimeout(done, WAIT));
        if (!on.current) return;
        const answer = await api.post("/api/licence/patreon/claim", { session } as never) as { pending?: boolean };
        if (!answer.pending) { take(answer); notify(t("active")); return stop(); }
      }
      if (on.current) onError(t("patreon.late"));
    } catch (e) { onError((e as Error).message); }
    stop();
  };
  return { waiting, start: () => void start(), stop };
}

export function Licence() {
  const { t } = useTranslation(["licence", "common"]);
  const { data } = useQuery({ ...licenceQuery, refetchOnMount: "always" });
  const lic = data as unknown as Full | undefined;
  const [key, setKey] = useState("");
  const [adding, setAdding] = useState(false);
  const [error, setError] = useState("");
  const file = useRef<HTMLInputElement>(null);
  const patreon = usePatreon(setError);
  const send = useMutation({
    mutationFn: async ({ run, said }: { what: "activate" | "renew" | "other"; run: () => Promise<unknown>; said: string }) => { setError(""); take(await run()); setAdding(false); notify(said); },
    onError: (e) => setError(e.message),
  });
  if (!lic) return <Note aria-live="polite">{t("common:loading")}</Note>;
  const state = stateOf(lic.state);
  const busy = send.isPending || patreon.waiting;
  const ends = lic.expires ? format.day(lic.expires) : t("licence:never");
  const problem = state === "expired" ? t("licence:problem.expired", { day: ends }) : state === "invalid" || state === "banned" || state === "not_covered" ? t(`licence:problem.${state}`) : "";
  const whenOf = (o: Other): string => { const s = stateOf(o.state); return s === "active" ? (o.expires ? t("licence:ends", { day: format.day(o.expires) }) : t("licence:neverEnds")) : s === "expired" ? t("licence:ended", { day: format.day(o.expires ?? 0) }) : t(`licence:other.${s}`); };
  const activate = () => { if (!key.trim()) return setError(t("licence:key.empty")); send.mutate({ what: "activate", said: t("licence:active"), run: () => api.post("/api/licence/activate", { key } as never) }, { onSuccess: () => setKey("") }); };
  const remove = async (o?: Other) => {
    const next = lic.others?.find((x) => x.state === "active");
    const agreed = await ask({
      title: t(o ? "licence:remove.other" : "licence:remove.title"), facts: [[t("licence:plan"), (o ?? lic).plan ?? ""], o ? [t("licence:status"), <span key="when" className="inline-block first-letter:uppercase">{whenOf(o)}</span>] : [t("licence:to"), lic.name ?? ""]],
      ...(!o && { note: next ? t("licence:remove.next", { plan: next.plan ?? "" }) : t("licence:remove.free") }), confirm: t("licence:remove.confirm"), danger: true,
    });
    if (agreed) send.mutate({ what: "other", said: t("licence:remove.done"), run: () => api.delete("/api/licence", o ? { query: { id: o.id } } : {}) });
  };
  const support = lic.patreon?.threshold_cents ? { of: lic.patreon.threshold_cents, now: lic.patreon.support_cents } : null;
  const origin = lic.origin ?? "";
  const renewed = lic.renewable ? ` ${t("licence:origin.renewed")}` : "";
  const from = origin.startsWith("env ") ? t("licence:origin.env", { name: origin.slice(4) }) + renewed : origin === "shared folder" ? t("licence:origin.shared") + renewed : "";
  const row = (name: string, value: string) => <><dt className="text-muted">{name}</dt><dd className="break-words">{value}</dd></>;
  return (
    <>
      <p className="flex items-center gap-2 font-medium">{t("licence:title")}<Pill tone={state === "active" ? "ok" : state === "none" ? undefined : "warn"}>{t(`licence:pill.${state}`)}</Pill></p>
      {lic.demo && <p>{t("licence:demo")}</p>}
      {state === "none" && <p className="rounded-md border border-bd bg-surface2 px-3 py-2 text-xs text-muted">{t("licence:free")} <button type="button" className="text-link underline" onClick={() => window.open(lic.pricing_url, "_blank", "noopener")}>{t("common:pro.plans")}</button></p>}
      {problem && <Callout>{problem}</Callout>}
      {state !== "none" && (
        <dl className="grid grid-cols-[8rem_1fr] gap-x-3 gap-y-1">
          {row(t("licence:plan"), lic.plan ?? "")}{row(t("licence:to"), [lic.name, ...(lic.email && lic.email !== lic.name ? [lic.email] : [])].filter(Boolean).join(" · "))}
          {lic.source === "patreon" && lic.renewable ? row(t("licence:renews"), t("licence:patron")) : row(t("licence:endsLabel"), ends + (lic.renewable && state === "active" ? ` · ${t("licence:automatically")}` : ""))}
        </dl>
      )}
      {!!lic.others?.length && (
        <div><h3 className="mb-1 text-xs font-medium">{t("licence:others")}</h3>
          <ul className="space-y-1">{lic.others.map((o) => <li key={o.id} className="flex items-center gap-2"><span className="min-w-0 flex-1 truncate">{`${o.plan || t("licence:title")} · ${whenOf(o)}`}</span><Button look="quiet" disabled={busy} onClick={() => void remove(o)}>{t("licence:remove.button")}</Button></li>)}</ul></div>
      )}
      {support && (
        <div className="space-y-1"><p className="flex justify-between"><span>{t("licence:lifetime")}</span><span className="text-muted">{t("licence:supported", { now: `$${Math.floor(support.now / 100)}`, of: `$${Math.floor(support.of / 100)}` })}</span></p>
          <Bar value={Math.min(100, (support.now / support.of) * 100)} label={t("licence:lifetime")} /><Note>{t("licence:lifetimeNote", { of: `$${Math.floor(support.of / 100)}` })}</Note></div>
      )}
      {(state !== "active" || adding) && (
        <div className="space-y-3">
          <Field label={t(state === "none" ? "licence:key.label" : state === "active" ? "licence:key.another" : "licence:key.new")}>
            <span className="flex gap-2"><Input value={key} spellCheck={false} placeholder={t("licence:key.hint")} data-testid="licence-key" onChange={(e) => setKey(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter") activate(); }} className="font-mono font-normal" /><SetButton look="primary" className="h-[2.125rem]" disabled={busy} onClick={activate}>{t(send.isPending && send.variables.what === "activate" ? "licence:key.busy" : "licence:key.go")}</SetButton></span>
          </Field>
          <div className="flex flex-wrap items-center gap-2 text-xs">
            <span className="text-faint">{t("licence:or")}</span><SetButton disabled={busy} onClick={() => file.current?.click()}>{t("licence:import")}</SetButton>
            <input ref={file} type="file" accept=".license,.key,.txt" hidden onChange={(e) => { const chosen = e.target.files?.[0]; e.target.value = ""; if (chosen) send.mutate({ what: "other", said: t("licence:active"), run: async () => api.post("/api/licence", { text: await chosen.text() } as never) }); }} />
            {patreon.waiting ? <><span className="text-muted">{t("licence:patreon.waiting")}</span><Button look="quiet" onClick={patreon.stop}>{t("common:cancel")}</Button></> : <SetButton disabled={busy} onClick={patreon.start}>{t("licence:patreon.button")}</SetButton>}
          </div>
          <Note><Trans t={t} i18nKey="licence:offline" values={{ url: lic.offline_url }} components={{ url: <span translate="no" className="font-mono select-all" /> }} /></Note>
        </div>
      )}
      {lic.renew_error && !error && <Callout>{lic.renew_error}</Callout>}
      {lic.pending_release > 0 && <Note>{t("licence:pending")}</Note>}
      {error && <Callout role="alert">{error}</Callout>}
      {state !== "none" && (
        <div className="flex flex-wrap items-center gap-2">
          {lic.renew_due && <SetButton disabled={busy} onClick={() => send.mutate({ what: "renew", said: t("licence:renewed"), run: () => api.post("/api/licence/renew") })}>{t(send.isPending && send.variables.what === "renew" ? "licence:renewing" : "licence:renewNow")}</SetButton>}
          {state === "active" && <SetButton look="quiet" onClick={() => { setAdding(!adding); setError(""); }}>{adding ? t("common:cancel") : t("licence:addAnother")}</SetButton>}
          {lic.stored ? <SetButton look="quiet" disabled={busy} onClick={() => void remove()}>{t("licence:remove.this")}</SetButton> : from && <Note>{from}</Note>}
        </div>
      )}
      {state !== "none" && lic.check_host && <Note>{t("licence:checked", { host: lic.check_host })}{lic.checked_at ? ` ${t("licence:lastCheck", { when: format.ago(lic.checked_at) })}` : ""}</Note>}
    </>
  );
}
