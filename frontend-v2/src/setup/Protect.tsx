import { useMutation } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { queryClient } from "@/data/client";
import { confirmKey, isKeyWanted, makeKey, recoveryQuery, skipKey } from "@/data/recovery";
import { type EncryptionLevel, LEVELS } from "@/panels/account/AccountForm";
import { KeyFields, KeyShown, NO_PROOF, useKeyForm } from "@/panels/recovery/KeyForm";
import { Button } from "@/ui/Button";
import { ask } from "@/ui/confirm/confirm";
import { Help } from "@/ui/Help";
import { notifyWarning } from "@/ui/notice";
import { Pill } from "@/ui/panel/parts";
import { Check, Facts, Field, Input, Note } from "@/ui/parts";
import { Answer, Hint, Page, Problem, Space } from "./parts";
import { goOn, goTo, kopiaOnes, saveHosts, setForm, useSetup } from "./state";

const SHORTEST = 8;
const set = useSetup.setState;

/** On to the recovery key where there is something to recover and nobody has decided about it yet. `password`: KopiaLens's own, typed just now. */
async function afterProtect(password = ""): Promise<void> {
  const recovery = await queryClient.fetchQuery({ ...recoveryQuery, staleTime: 0 }).catch(() => undefined);
  const isWorth = recovery && (recovery.asks_for !== "repositories" || recovery.repos.some((r) => r.state !== "impossible"));
  if (!isWorth || !isKeyWanted(recovery)) return goOn("protect");
  // Without what it needs, the page asks for it
  set({ draft: await makeKey({ password }).catch(() => null) });
  goTo("key");
}

/** Who can open KopiaLens, and how its index is stored. */
function Form() {
  const { t } = useTranslation(["setup", "account", "connect", "common"]);
  const { about, form, hasAccount, usedKopia, added } = useSetup();
  // Encryption failed after the account was made: the way on is without encryption, not without the account.
  const leave = (how: () => void) => { if (hasAccount) set({ protection: "account" }); how(); };
  const missing = (): string => {
    if (!form.username.trim()) return t("account:errors.name");
    if (form.password.length < SHORTEST) return t("account:errors.short", { count: SHORTEST });
    if (form.password !== form.again) return t("account:errors.differ");
    if (form.level === "off" || form.same) return "";
    if (form.encryption.length < SHORTEST) return t("setup:protect.encryptionShort", { count: SHORTEST });
    return form.encryption === form.encryptionAgain ? "" : t("setup:protect.encryptionDiffer");
  };
  const go = useMutation({
    mutationFn: async () => {
      const problem = missing();
      if (problem) throw new Error(problem);
      // A second try after encryption failed keeps the account of the first.
      if (!useSetup.getState().hasAccount) {
        await api.post("/api/account/create", { username: form.username.trim(), password: form.password, code: "" });
        set({ hasAccount: true });
      }
      await saveHosts();
      if (form.level !== "off") {
        const answer = await api.post("/api/encryption/setup", { password: form.same ? form.password : form.encryption, remember: form.remember, level: form.level }) as { status?: { remember_state?: string } };
        await api.post("/api/encryption/level", { level: form.level, password: "" }).catch((e: Error) => notifyWarning(t("account:notRewriting", { reason: e.message })));
        set({ hasEncrypted: true, remembered: answer.status?.remember_state ?? "" });
      }
      const { password } = form;
      setForm({ password: "", again: "", encryption: "", encryptionAgain: "" });
      // Only now: this page would go away while encryption is still being set up.
      set({ protection: "account" });
      await afterProtect(password);
    },
  });
  const skip = useMutation({
    mutationFn: async () => {
      if (about?.profile === "server") {
        const agreed = await ask({ title: t("setup:skipProtect.title"), body: t(about.ingress ? "setup:openHome" : "setup:openToAll"), note: t("setup:skipProtect.note"), confirm: t("setup:skipProtect.confirm"), danger: !about.ingress });
        if (!agreed) return;
      }
      await api.post("/api/account/enabled", { on: false, password: "" });
      await saveHosts();
      set({ protection: "skipped" });
      await afterProtect();
    },
  });
  if (!about) return null;
  const busy = go.isPending || skip.isPending;
  const secret = (label: string, value: "password" | "again" | "encryption" | "encryptionAgain") => (
    <Field label={label}><Input type="password" value={form[value]} autoComplete="new-password" data-testid={`setup-${value}`} onChange={(e) => setForm({ [value]: e.target.value })} /></Field>
  );
  const legend = "mb-1 flex items-center gap-2 font-medium";
  // Someone new has just made up a password, and is asked for another one.
  const isSecond = usedKopia === "no" && !about.rerun && kopiaOnes(added).length > 0;
  return (
    <form onSubmit={(e) => { e.preventDefault(); if (!busy) go.mutate(); }}>
      <Page title={t("setup:protect.title")} docs={["getting-started", "2-protect-kopialens", t("setup:protect.about")]} lead={t(isSecond ? "setup:protect.second" : "setup:protect.lead")} gap="space-y-5" data-testid="setup-protect"
        footer={<><Button disabled={busy} onClick={() => leave(() => goTo("connect"))}>{t("common:back")}</Button><Space /><Button look="quiet" disabled={busy} data-testid="setup-skip-protect" onClick={() => (hasAccount ? leave(() => goOn("protect")) : skip.mutate())}>{t("setup:protect.skip")}</Button>
          <Button type="submit" look="primary" disabled={busy} data-testid="setup-next">{t(go.isPending ? "setup:protect.busy" : "setup:continue")}</Button></>}>
        <fieldset disabled={busy} className="space-y-2">
          <legend className={legend}>{t("account:signIn")}</legend>
          <Field label={t("account:username")} className="max-w-xs phone:max-w-none"><Input value={form.username} autoComplete="username" spellCheck={false} onChange={(e) => setForm({ username: e.target.value })} /></Field>
          <div className="grid gap-2 sm:grid-cols-2">{secret(t("setup:protect.password"), "password")}{secret(t("connect:confirmPassword"), "again")}</div>
        </fieldset>
        <fieldset disabled={busy} className="space-y-2">
          <legend className={legend}>{t("account:encryption")}<Help docs="encryption#levels">{t("setup:protect.encryptionTip")}</Help></legend>
          {LEVELS.map((l) => (
            <Answer key={l} name="encryption" on={form.level === l} title={t(`account:levels.${l}.name`)} mark={l === "index" && <span className="ml-1.5"><Pill tone="ok">{t("connect:recommended")}</Pill></span>}
              note={t(`account:levels.${l}.note`)} tip={t(`setup:levelTips.${l}`)} onChoose={() => setForm({ level: l })} />
          ))}
          {form.level !== "off" && (
            <div className="kl-arrive space-y-2 pt-1">
              <Check checked={form.same} data-testid="setup-same" onChange={(e) => setForm({ same: e.target.checked })}>{t("setup:protect.same")}</Check>
              {!form.same && <div className="grid gap-2 sm:grid-cols-2">{secret(t("account:encryptionPassword"), "encryption")}{secret(t("account:confirm"), "encryptionAgain")}</div>}
              {about.docker ? <Note>{t("setup:protect.docker")}</Note> : <Check checked={form.remember} onChange={(e) => setForm({ remember: e.target.checked })}><Hint tip={t("setup:protect.rememberTip")}>{t("account:remember")}</Hint></Check>}
              <Note>{t("setup:protect.keyNext")}</Note>
            </div>
          )}
        </fieldset>
        {about.profile === "server" && (
          <fieldset disabled={busy} className="space-y-1">
            <legend className={legend}>{t("setup:protect.remote")}</legend>
            <Field label={<span>{t("setup:protect.hosts")} <span className="font-normal text-muted">{t("connect:optional")}</span></span>}><Input value={form.hosts} spellCheck={false} placeholder="backups.example.com" onChange={(e) => setForm({ hosts: e.target.value })} className="font-normal" /></Field>
            <Note>{t("setup:protect.hostsNote")}</Note>
          </fieldset>
        )}
        <Problem of={go.error ?? skip.error} />
      </Page>
    </form>
  );
}

/** What was chosen already, when coming back to this page. */
function Chosen() {
  const { t } = useTranslation(["setup", "account", "common"]);
  const { about, protection, hasEncrypted, form } = useSetup();
  const was = about?.encryption_level ?? "off";
  const level: EncryptionLevel = hasEncrypted ? form.level : was;
  return (
    <Page title={t("setup:protect.title")} docs={["getting-started", "2-protect-kopialens", t("setup:protect.about")]} data-testid="setup-protected"
      footer={<><Button onClick={() => goTo("connect")}>{t("common:back")}</Button><Space /><Button look="primary" data-testid="setup-next" onClick={() => void afterProtect()}>{t("setup:continue")}</Button></>}>
      <Facts rows={[
        [t("account:signIn"), <span key="on" className="flex items-center gap-2">{t(protection === "account" ? "setup:on" : "setup:off")}{protection === "skipped" && <Button className="h-5.5" onClick={() => set({ protection: "" })}>{t("setup:change")}</Button>}</span>],
        [t("account:encryption"), t(`account:levels.${level}.name`)],
      ]} />
      <Note>{t("setup:protect.later")}</Note>
    </Page>
  );
}

export const Protect = () => (useSetup((s) => s.protection) === "" ? <Form /> : <Chosen />);

/** One key for a forgotten password, for the backups and KopiaLens. It can be put off, and stays in Settings. */
export function SaveKey() {
  const { t } = useTranslation(["recovery", "setup"]);
  const draft = useSetup((s) => s.draft);
  const form = useKeyForm();
  const [hasKey, setHasKey] = useState(false);
  const [proof, setProof] = useState(NO_PROOF);
  const made = hasKey ? null : draft;
  const on = () => { set({ draft: null }); goOn("key"); };
  const go = useMutation({
    mutationFn: async () => {
      if (made) return confirmKey({ id: made.id, ending: proof.ending, has_file: proof.hasFile }).then(on);
      const next = await form.make.mutateAsync(hasKey);
      if (!hasKey) return set({ draft: next });
      return confirmKey({ id: next.id, ending: next.key.slice(-4) }).then(on);
    },
  });
  const skip = useMutation({ mutationFn: () => skipKey(), onSuccess: on });
  const busy = go.isPending || skip.isPending;
  const isReady = made ? proof.ending.trim().length === 4 : !!form.recovery && (!hasKey || !!form.key.trim());
  return (
    <form onSubmit={(e) => { e.preventDefault(); if (!busy && isReady) go.mutate(); }}>
      <Page title={t("recovery:save.title")} docs={["recovery-key", "", t("recovery:name")]} lead={`${t("recovery:what")} ${t("recovery:none.note")}`} gap="space-y-3" data-testid="setup-key"
        footer={<><Space /><Button look="quiet" disabled={busy} data-testid="setup-skip-key" onClick={() => skip.mutate()}>{t("recovery:save.skip")}</Button>
          <Button type="submit" look="primary" disabled={busy || !isReady} data-testid="setup-next">{t(made ? "recovery:save.continue" : hasKey ? "recovery:form.goHave" : "recovery:form.go")}</Button></>}>
        {made ? <KeyShown made={made} detailOf={form.detailOf} nameOf={form.nameOf} proof={proof} onProof={setProof} /> : <KeyFields form={form} hasKey={hasKey} />}
        <Note><button type="button" className="tap text-link underline underline-offset-2" data-testid="recovery-switch" onClick={() => { setHasKey(!hasKey); go.reset(); form.make.reset(); }}>{t(hasKey ? "recovery:form.back" : "recovery:none.have")}</button></Note>
        {!form.make.error && <Problem of={go.error ?? skip.error} />}
      </Page>
    </form>
  );
}
