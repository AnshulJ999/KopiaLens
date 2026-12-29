import { useMutation, useQuery } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { appUrl, boot } from "@/boot";
import { accountQuery, encryptionQuery, isEncrypted, takeState } from "@/data/account";
import { useRepoLabel } from "@/data/repoNames";
import * as format from "@/format/format";
import { type EncryptionLevel, showAccountForm } from "@/panels/account/AccountForm";
import { ask } from "@/ui/confirm/confirm";
import { notify, notifyFailure } from "@/ui/notice";
import { Pill } from "@/ui/panel/parts";
import { Check, Note } from "@/ui/parts";
import { useSaving } from "@/ui/useSaving";
import { Select, SetButton } from "../controls";
import { reloadSettings } from "../data";
import { openSettings } from "../openSettings";
import { useSaved } from "../values";

/** A line with its name, what can be done about it, and what that means. */
export const Line = ({ name, children, note, warn }: { name: ReactNode; children?: ReactNode; note?: ReactNode; warn?: boolean }) => (
  <div>
    <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2"><span className="font-medium">{name}</span>{children}</div>
    {note && <Note className={warn ? "mt-1 text-warn" : "mt-1"}>{note}</Note>}
  </div>
);
const Loading = () => <Note aria-live="polite">{useTranslation("common").t("loading")}</Note>;
const toSignIn = () => { location.href = appUrl("/login"); };

export function Account() {
  const { t } = useTranslation("account");
  const { data: account } = useQuery(accountQuery);
  const days = useSaved()?.kopialens.session_days;
  const signIn = useMutation({
    mutationFn: async (on: boolean) => {
      let password = "";
      if (!on) {
        const answer = await ask({ title: t("off.title"), callout: t("off.callout"), note: t("off.note"), confirm: t("off.confirm"), danger: true, ...(account?.protected && { input: { label: t("yourOwnPassword"), type: "password" as const } }) });
        if (!answer) return;
        password = answer.value;
      }
      takeState(await api.post("/api/account/enabled", { on, password }));
      notify(t(on ? "signInOn" : "signInOff"));
    },
    onError: notifyFailure,
  });
  const { shown: asksPassword, busy, choose } = useSaving(!!account?.sign_in_on, signIn.mutateAsync);
  const signOutAll = async () => {
    if (await ask({ title: t("all.title"), body: t("all.body"), confirm: t("all.confirm") })) await api.post("/api/account/sign-out-all").then(toSignIn, notifyFailure);
  };
  if (!account) return <Loading />;
  if (!account.has_account) return <Line name={t("signIn")} note={t("openToAll", { off: t("isOff") })} warn><SetButton data-testid="create-account" onClick={() => showAccountForm("create")}>{t("createButton")}</SetButton></Line>;
  const passwordNote = account.unlocks_encryption ? t("both") : account.encryption?.configured ? t("separate") : null;
  return (
    <>
      <Line name={t("signIn")} note={!account.sign_in_on && t("openToAll", { off: "" }).trim()} warn>
        <Check checked={asksPassword} disabled={busy} data-testid="sign-in" onChange={(e) => choose(e.target.checked)}>{t("requirePassword")}</Check>
      </Line>
      <Line name={t("username")}><span className="flex items-center gap-3"><span className="text-xs" translate="no">{account.username}</span><SetButton onClick={() => showAccountForm("username")}>{t("change")}</SetButton></span></Line>
      <Line name={t("password")} note={passwordNote}><SetButton onClick={() => showAccountForm("password")}>{t("changePassword")}</SetButton></Line>
      {account.sign_in_on && (
        <>
          {!boot.homeAssistant && <Line name={t("thisBrowser")}><SetButton onClick={() => void api.post("/api/auth/logout").catch(() => { /* the sign-in page follows either way */ }).then(toSignIn)}>{t("signOut")}</SetButton></Line>}
          <Line name={t("otherDevices")} note={t("all.note")}><SetButton onClick={() => void signOutAll()}>{t("all.button")}</SetButton></Line>
        </>
      )}
      <h3 className="border-t border-bd-soft pt-4 text-xs font-semibold">{t("advanced")}</h3>
      <Line name={t("staySignedIn")} note={t("staySignedInNote")}>
        <Select value={days} aria-label={t("staySignedIn")} onChange={(e) => void api.post("/api/settings", { kopialens: { session_days: Number(e.target.value) } }).then(() => { void reloadSettings(); notify(t("saved")); }, notifyFailure)}>
          {account.session_choices.map((d) => <option key={d} value={d}>{t(`days.${d}` as "days.1", { defaultValue: t("daysCount", { count: d }) })}</option>)}
        </Select>
      </Line>
    </>
  );
}

export function Encryption() {
  const { t } = useTranslation("account");
  const label = useRepoLabel();
  const { data: account } = useQuery(accountQuery);
  const { data: e } = useQuery(encryptionQuery);
  const remember = useMutation({
    mutationFn: (on: boolean) => api.post("/api/encryption/remember", { on }),
    onSuccess: (answer, on) => { takeState(answer); notify(t((answer as { status?: { remember_state?: string } }).status?.remember_state === "waiting" ? "keychain.waitingShort" : on ? "unlocksItself" : "asksEachTime")); },
    onError: notifyFailure,
  });
  const { shown: unlocksItself, busy, choose } = useSaving(!!e?.remembered, remember.mutateAsync);
  const lock = async () => {
    if (await ask({ title: t("lock.title"), body: t("lock.note"), confirm: t("lock.button") })) await api.post("/api/encryption/lock").then(() => location.reload(), notifyFailure);
  };
  if (!e) return <Loading />;
  const on = isEncrypted(e);
  const level = (on ? e.level : "off") as EncryptionLevel;
  const pending = on ? [...e.pending.map(label), ...(e.files_pending ? [t("otherFiles")] : []), ...(e.drives_pending ? [t("driveLists")] : [])] : [];
  const aside = e.set_aside ?? [];
  const state = e.remember_state;
  const turnOn = () => showAccountForm(e.configured ? "level" : "encrypt");
  return (
    <>
      <p className="flex items-center gap-2 font-medium">{t("encryption")}<Pill tone={!on ? undefined : e.unlocked ? "ok" : "warn"}>{t(!on ? "isOffShort" : e.unlocked ? "onUnlocked" : "onLocked")}</Pill></p>
      <Line name={t("level")} note={<>{t(`levels.${level}.note`)}{pending.length > 0 && <span className="block text-warn">{t("pending", { what: pending.join(", ") })}</span>}</>}>
        <span className="flex items-center gap-3"><span className="text-xs">{t(`levels.${level}.name`)}</span><SetButton data-testid="encryption-level" onClick={on ? () => showAccountForm("level", level) : turnOn}>{t(on ? "changeLevel" : "turnOn")}</SetButton></span>
      </Line>
      {on && (
        <>
          <Line name={t("unlockItself")} note={t(state === "waiting" ? "keychain.waiting" : state === "unavailable" ? "keychain.refused" : "rememberOff")} warn={state === "waiting" || state === "unavailable"}>
            <Check checked={unlocksItself} disabled={state === "waiting" || busy} onChange={(x) => choose(x.target.checked)}>{t("onThisComputer")}</Check>
          </Line>
          <Line name={t("password")} note={account?.unlocks_encryption ? t("sameAsSignIn") : account?.has_account ? t("separateFromSignIn") : null}>
            <span className="flex flex-wrap gap-2">
              {account?.unlocks_encryption ? <SetButton onClick={() => showAccountForm("split")}>{t("useSeparate")}</SetButton> : (
                <><SetButton onClick={() => showAccountForm("encryptionPassword")}>{t("change")}</SetButton>{account?.has_account && <SetButton onClick={() => showAccountForm("join")}>{t("useSignIn")}</SetButton>}</>
              )}
            </span>
          </Line>
          <Line name={t("recoveryKey")} note={t(e.has_recovery ? "hasRecovery" : "noRecovery")} warn={!e.has_recovery}><SetButton data-testid="to-recovery" onClick={() => openSettings("recovery")}>{t("openRecovery")}</SetButton></Line>
          <Line name={t("lock.name")} note={t("lock.note")}><SetButton onClick={() => void lock()}>{t("lock.button")}</SetButton></Line>
        </>
      )}
      {e.configured && <div className="border-t border-bd pt-3"><Line name={t("startOver.name")} note={t("startOver.note")}><SetButton look="danger-line" onClick={() => showAccountForm("startOver")}>{t("startOver.button")}</SetButton></Line></div>}
      {aside.length > 0 && <Note className="break-all text-warn">{t("aside", { count: aside.length, size: format.size(aside.reduce((n, x) => n + (x.bytes ?? 0), 0)), folders: aside.map((x) => x.path).join(", ") })}</Note>}
    </>
  );
}
