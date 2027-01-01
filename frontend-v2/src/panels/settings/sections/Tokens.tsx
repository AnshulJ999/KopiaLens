import { useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { Level } from "@/actions/action";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { queryClient } from "@/data/client";
import * as format from "@/format/format";
import { Approvals } from "@/panels/approvals/Approvals";
import { Button } from "@/ui/Button";
import { ask } from "@/ui/confirm/confirm";
import { copyText } from "@/ui/copy";
import { notify, notifyFailure } from "@/ui/notice";
import { Field, Input, Note } from "@/ui/parts";
import { HIGH, Select, SetButton } from "../controls";
import { tokensQuery } from "../data";

type All = Answer<"/api/tokens", "get">;
type Token = All["tokens"][number];
const take = (answer: unknown) => queryClient.setQueryData(tokensQuery.queryKey, answer as All);

function useWords() {
  const { t } = useTranslation(["tokens", "actions"]);
  return {
    level: (mode: string | null) => (mode ? t(`actions:level.${mode as Level}`) : ""),
    days: (d: number) => t(`tokens:expiry.${d}` as "tokens:expiry.30", { defaultValue: t("tokens:expiryDays", { count: d }) }),
  };
}
const password = async (title: string, body: string, label: string, confirm: string): Promise<string | null> =>
  (await ask({ title, body, input: { label, type: "password" }, confirm }))?.value || null;

function EditToken({ token, all, onDone }: { token: Token; all: All; onDone: () => void }) {
  const { t } = useTranslation(["tokens", "common"]);
  const { level, days: daysOf } = useWords();
  const [name, setName] = useState(token.name);
  const [mode, setMode] = useState(token.mode ?? "read_only");
  const [days, setDays] = useState("");
  const save = useMutation({
    mutationFn: async () => {
      if (!name.trim()) throw new Error(t("tokens:needsName"));
      const body: Record<string, unknown> = { ...(name.trim() !== token.name && { name: name.trim() }), ...(mode !== token.mode && { mode }), ...(days !== "" && { days: Number(days) }) };
      if (!Object.keys(body).length) return onDone();
      const raises = "mode" in body && all.modes.indexOf(mode) > all.modes.indexOf(token.mode ?? "read_only");
      const lasts = days !== "" && !!token.expires && (Number(days) === 0 || Date.now() / 1000 + Number(days) * 86_400 > token.expires + 3600);
      if ((raises || lasts) && all.sign_in) {
        const typed = await password(t("tokens:edit.title", { name: token.name }), raises ? t("tokens:edit.raises", { level: level(mode) }) : t("tokens:edit.lasts"), t("tokens:password"), t("tokens:edit.save"));
        if (!typed) return;
        body.password = typed;
      }
      take(await api.patch("/api/tokens/{token_id}", body as never, { path: { token_id: token.id } }));
      notify(t("tokens:edit.saved"));
      onDone();
    },
    onError: notifyFailure,
  });
  return (
    <form className="flex flex-wrap items-end gap-2 border-t border-bd-soft px-2.5 py-2" onSubmit={(e) => { e.preventDefault(); save.mutate(); }}>
      <Field label={t("tokens:name")} className="min-w-48 flex-1"><Input value={name} maxLength={40} onChange={(e) => setName(e.target.value)} className={HIGH} /></Field>
      <Field label={t("tokens:permission")}><Select value={mode} onChange={(e) => setMode(e.target.value as typeof mode)}>{all.modes.map((m) => <option key={m} value={m}>{level(m)}</option>)}</Select></Field>
      <Field label={t("tokens:expires")}><Select value={days} onChange={(e) => setDays(e.target.value)}><option value="">{t("tokens:edit.keep")}</option>{all.expiry_days.map((d) => <option key={d} value={d}>{d ? t("tokens:edit.fromNow", { days: daysOf(d) }) : daysOf(0)}</option>)}</Select></Field>
      <SetButton type="submit" disabled={save.isPending}>{t("tokens:edit.save")}</SetButton><SetButton look="quiet" onClick={onDone}>{t("common:cancel")}</SetButton>
    </form>
  );
}

const Both = ({ wide, phone }: { wide: string; phone: string }) => <span className="text-muted"><span className="phone:hidden">{wide}</span><span className="hidden phone:inline">{phone}</span></span>;

/** Keys for scripts, the command line and AI agents, and what they asked to do. */
export function Tokens() {
  const { t } = useTranslation(["tokens", "common"]);
  const { data: all } = useQuery(tokensQuery);
  const { level, days: daysOf } = useWords();
  const [name, setName] = useState("");
  const [mode, setMode] = useState<string>("read_only");
  const [days, setDays] = useState("90");
  const [made, setMade] = useState<{ name: string; secret: string } | null>(null);
  const [editing, setEditing] = useState("");
  const create = useMutation({
    mutationFn: async () => {
      if (!all) return;
      if (!name.trim()) throw new Error(t("tokens:needsName"));
      let typed: string | null = null;
      if (mode !== "read_only" && all.sign_in) {
        typed = await password(t("tokens:create.title", { level: level(mode) }), t("tokens:create.body"), t("tokens:password"), t("tokens:create.button"));
        if (!typed) return;
      }
      const answer = await api.post("/api/tokens", { name: name.trim(), mode, days: Number(days), password: typed } as never) as unknown as All & { created: Token; secret: string };
      take(answer);
      setMade({ name: answer.created.name, secret: answer.secret });
      setName("");
    },
    onError: notifyFailure,
  });
  const revoke = async (token: Token) => {
    if (!await ask({ title: t("tokens:revoke.title", { name: token.name }), body: t("tokens:revoke.body"), confirm: t("tokens:revoke.confirm"), danger: true })) return;
    await api.delete("/api/tokens/{token_id}", { path: { token_id: token.id } }).then((answer) => { take(answer); if (made?.name === token.name) setMade(null); notify(t("tokens:revoke.done")); }, notifyFailure);
  };
  if (!all) return <Note aria-live="polite">{t("common:loading")}</Note>;
  return (
    <>
      <Note>{t("tokens:what")}</Note>
      <Approvals />
      {!all.sign_in && <p data-testid="tokens-open" className="rounded-md border border-bd bg-surface2 px-3 py-2 text-xs">{t("tokens:signInOff")}</p>}
      <form className="space-y-2" onSubmit={(e) => { e.preventDefault(); create.mutate(); }}>
        <h3 className="font-medium">{t("tokens:create.heading")}</h3>
        <div className="flex flex-wrap items-end gap-2">
          <Field label={t("tokens:name")} className="min-w-48 flex-1"><Input value={name} maxLength={40} placeholder={t("tokens:create.hint")} data-testid="token-name" onChange={(e) => setName(e.target.value)} className={HIGH} /></Field>
          <Field label={t("tokens:permission")}><Select value={mode} data-testid="token-mode" onChange={(e) => setMode(e.target.value)} className="w-44">{all.modes.map((m) => <option key={m} value={m}>{level(m)}</option>)}</Select></Field>
          <Field label={t("tokens:create.after")}><Select value={days} onChange={(e) => setDays(e.target.value)} className="w-32">{all.expiry_days.map((d) => <option key={d} value={d}>{daysOf(d)}</option>)}</Select></Field>
          <SetButton type="submit" data-testid="token-create" disabled={create.isPending}>{t(create.isPending ? "tokens:create.busy" : "tokens:create.button")}</SetButton>
        </div>
        <Note>{t("tokens:create.note")}</Note>
      </form>
      {made && (
        <div data-testid="token-new" className="space-y-2 rounded-md border border-ok-bd bg-ok-bg px-3 py-2">
          <p className="text-xs"><b className="font-medium">{made.name}</b>: {t("tokens:new.once")}</p>
          <div className="flex items-center gap-2"><Input readOnly value={made.secret} aria-label={t("tokens:new.label")} onFocus={(e) => e.target.select()} className="flex-1 font-mono text-xs" /><Button onClick={() => copyText(made.secret)}>{t("common:copy")}</Button><Button look="quiet" onClick={() => setMade(null)}>{t("common:done")}</Button></div>
        </div>
      )}
      <div className="space-y-1">
        <h3 className="font-medium">{t("tokens:list")}</h3>
        {!all.tokens.length && <Note>{t("tokens:none")}</Note>}
        {all.tokens.length > 0 && (
          // Without its headings, each value on a phone says what it is.
          <ul data-testid="token-list" className="grid grid-cols-[minmax(8rem,1fr)_auto_auto_auto_auto] gap-x-5 divide-y divide-bd-soft text-xs phone:block">
            <li aria-hidden className="col-span-full grid grid-cols-subgrid py-1 text-muted phone:hidden"><span>{t("tokens:name")}</span><span>{t("tokens:permission")}</span><span>{t("tokens:expires")}</span><span>{t("tokens:lastUsed")}</span></li>
            {all.tokens.map((token) => (
              <li key={token.id} className="col-span-full grid grid-cols-subgrid phone:block">
                <div className="col-span-full grid grid-cols-subgrid items-center gap-y-1 py-1.5 phone:flex phone:flex-wrap phone:gap-x-3">
                  <span className="truncate font-medium phone:w-full" title={token.name}>{token.name}</span><span>{level(token.mode)}</span>
                  {token.expired ? <span className="text-warn">{t("tokens:expired", { day: format.day(token.expires ?? 0) })}</span>
                    : <Both wide={token.expires ? format.day(token.expires) : daysOf(0)} phone={token.expires ? t("tokens:until", { day: format.day(token.expires) }) : t("tokens:never")} />}
                  <Both wide={token.last_used ? format.moment(token.last_used) : daysOf(0)} phone={token.last_used ? t("tokens:used", { when: format.moment(token.last_used) }) : t("tokens:notUsed")} />
                  <span className="flex gap-1"><Button look="quiet" className="h-5.5" onClick={() => setEditing(editing === token.id ? "" : token.id)}>{t("tokens:edit.button")}</Button><Button look="quiet" className="h-5.5" onClick={() => void revoke(token)}>{t("tokens:revoke.button")}</Button></span>
                </div>
                {editing === token.id && <div className="col-span-full"><EditToken token={token} all={all} onDone={() => setEditing("")} /></div>}
              </li>
            ))}
          </ul>
        )}
      </div>
    </>
  );
}
