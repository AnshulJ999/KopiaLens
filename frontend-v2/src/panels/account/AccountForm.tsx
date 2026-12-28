import { useMutation, useQuery } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { accountQuery, encryptionQuery, reloadAccount, takeState } from "@/data/account";
import { useRepoLabel } from "@/data/repoNames";
import * as format from "@/format/format";
import { leaveNote } from "@/state/browser";
import { Button } from "@/ui/Button";
import { copyText } from "@/ui/copy";
import { download } from "@/ui/download";
import { notify } from "@/ui/notice";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Callout, Check, Facts, Field, Input, Note } from "@/ui/parts";

export type Form = "create" | "username" | "password" | "split" | "join" | "encryptionPassword" | "encrypt" | "level" | "recovery" | "startOver";
export const LEVELS = ["off", "index", "full"] as const;
export type EncryptionLevel = (typeof LEVELS)[number];
const SHORTEST = 8;
/** Forms that set a new password, which is typed twice. */
const SETS_NEW: ReadonlySet<Form> = new Set(["create", "password", "split", "encryptionPassword"]);
const ASKS_CURRENT: ReadonlySet<Form> = new Set(["password", "split", "join", "encryptionPassword", "recovery"]);

const Choice = ({ on, title, note, name, onChoose, mark }: { on: boolean; title: string; note: ReactNode; name: string; onChoose: () => void; mark?: string }) => (
  <label className="flex items-start gap-2 text-xs"><input type="radio" name={name} checked={on} onChange={onChoose} className="mt-0.5" /><span><b className="font-semibold">{title}</b>{mark && ` ${mark}`} <span className="text-muted">{note}</span></span></label>
);

function Buttons({ form, busy, off }: { form: Form; busy: boolean; off?: boolean }) {
  const { t } = useTranslation(["account", "common"]);
  return (
    <>
      <Button onClick={useClosePanel()}>{t("common:cancel")}</Button>
      <Button type="submit" form="account-form" look={form === "startOver" ? "danger" : "primary"} disabled={busy || !!off} data-testid="account-go">
        {t(busy ? form === "encrypt" ? "account:busy.encrypt" : form === "startOver" ? "account:busy.startOver" : "account:busy.save" : `account:forms.${form}.go`)}
      </Button>
    </>
  );
}

/** One form for everything about signing in and encryption that needs a password or a choice. */
function AccountForm({ form, level: first, onClose }: { form: Form; level: EncryptionLevel; onClose: () => void }) {
  const { t } = useTranslation("account");
  const { data: account } = useQuery(accountQuery);
  const { data: encryption } = useQuery(encryptionQuery);
  const { data: reset } = useQuery({ queryKey: ["app", "encryption-reset"], queryFn: ({ signal }) => api.get("/api/encryption/reset-preview", { signal }), enabled: form === "startOver", staleTime: 0 });
  const label = useRepoLabel();
  const [name, setName] = useState(form === "username" ? account?.username ?? "" : "admin");
  const [current, setCurrent] = useState("");
  const [password, setPassword] = useState("");
  const [again, setAgain] = useState("");
  const [code, setCode] = useState("");
  const [level, setLevel] = useState<EncryptionLevel>(first);
  const [ownPassword, setOwnPassword] = useState(false);
  const [keep, setKeep] = useState(true);
  const [files, setFiles] = useState<"delete" | "aside" | null>(null);
  const shared = !!account?.unlocks_encryption;
  const hasAccount = !!account?.has_account;
  const usesSignIn = form === "encrypt" && hasAccount && !ownPassword;
  const setsNew = SETS_NEW.has(form) || (form === "encrypt" && !usesSignIn);
  const lowers = form === "level" && !!encryption?.configured && LEVELS.indexOf(level) < LEVELS.indexOf(encryption.level as EncryptionLevel);
  const needsCode = form === "create" && !!account?.first_run?.needs_code;

  const missing = (): string => {
    if ((form === "create" || form === "username") && !name.trim()) return t("errors.name");
    if (ASKS_CURRENT.has(form) && !current) return t("errors.current");
    if (lowers && !current) return t("errors.lower");
    if ((setsNew || form === "join" || form === "encrypt") && !password) return t("errors.password");
    if (setsNew && password.length < SHORTEST) return t("errors.short", { count: SHORTEST });
    if (setsNew && password !== again) return t("errors.differ");
    if (needsCode && !code.trim()) return t("errors.code");
    if (form === "startOver" && !files) return t("errors.files");
    return "";
  };
  const done = (answer: unknown, message: string) => { takeState(answer); void reloadAccount(); notify(message); onClose(); };

  const send = async (): Promise<void> => {
    switch (form) {
      case "create": return done(await api.post("/api/account/create", { username: name.trim(), password, code: code.trim() }), t("done.create"));
      case "username": return done(await api.post("/api/account/username", { username: name.trim() }), t("done.username"));
      case "password": {
        const answer = await api.post("/api/account/password", { current, new: password }) as { both?: boolean };
        return done(answer, t(answer.both ? "done.passwordBoth" : "done.password"));
      }
      case "split": return done(await api.post("/api/account/encryption/split", { current, encryption_password: password }), t("done.split"));
      case "join": return done(await api.post("/api/account/encryption/join", { password: current, encryption_password: password }), t("done.join"));
      case "encryptionPassword": return done(await api.post("/api/encryption/change-password", { old: current, new: password }), t("done.encryptionPassword"));
      case "level": return done(await api.post("/api/encryption/level", { level, password: lowers ? current : "" }), t("done.level", { level: t(`levels.${level}.name`) }));
      case "recovery": {
        const answer = await api.post("/api/encryption/recovery-key", { password: current }) as { recovery_key: string };
        takeState(answer);
        onClose();
        return showRecoveryKey(answer.recovery_key);
      }
      case "encrypt": {
        const answer = await api.post("/api/encryption/setup", { password, remember: keep, recovery: true, level }) as { recovery_key?: string };
        // The key is shown whatever happens next, since it can never be shown again.
        const notes: string[] = [];
        await api.post("/api/encryption/level", { level }).catch((e: Error) => notes.push(t("notRewriting", { reason: e.message })));
        await reloadAccount();
        const now = await api.get("/api/account");
        if (usesSignIn && now.has_account && !now.unlocks_encryption) notes.push(t("notSignIn"));
        onClose();
        return showRecoveryKey(answer.recovery_key ?? "", notes.join(" "));
      }
      case "startOver": {
        const answer = await api.post("/api/encryption/reset", { confirm: true, keep_copy: files === "aside" }) as { kept_copy?: string; failed?: number };
        const left = answer.failed ? ` ${t(answer.kept_copy ? "startOver.notMoved" : "startOver.notDeleted", { count: answer.failed })}` : "";
        leaveNote((answer.kept_copy ? t("startOver.moved", { folder: answer.kept_copy }) : t("startOver.deleted")) + left);
        return location.reload();
      }
    }
  };
  const go = useMutation({ mutationFn: async () => { const problem = missing(); if (problem) throw new Error(problem); await send(); } });
  const levelNote = (l: EncryptionLevel) => t(`levels.${l}.note`);
  const currentLabel = form === "join" ? t("signInPassword") : form === "encryptionPassword" ? t("currentEncryption") : form === "recovery" ? t(shared ? "password" : "encryptionPassword") : t("currentPassword");
  const newLabel = form === "encrypt" ? t(usesSignIn ? "yourPassword" : "encryptionPassword") : t(form === "create" ? "password" : form === "split" ? "newEncryption" : "newPassword");
  const secret = (value: string, set: (v: string) => void, complete: string, testid?: string) => <Input type="password" value={value} autoComplete={complete} data-testid={testid} onChange={(e) => set(e.target.value)} />;
  return (
    <Panel id={`account-${form}`} size="question" title={t(`forms.${form}.title`)} onClose={onClose} footer={{ end: <Buttons form={form} busy={go.isPending} off={form === "startOver" && !files} /> }}>
      <form id="account-form" className="space-y-3 p-4" onSubmit={(e) => { e.preventDefault(); go.mutate(); }}>
        {(form === "create" || form === "username") && <Field label={t("username")}><Input value={name} autoComplete="username" spellCheck={false} onChange={(e) => setName(e.target.value)} /></Field>}
        {ASKS_CURRENT.has(form) && <Field label={currentLabel}>{secret(current, setCurrent, "current-password", "account-current")}</Field>}
        {form === "join" && <Field label={t("currentEncryption")}>{secret(password, setPassword, "off")}</Field>}
        {form === "encrypt" && (
          <>
            <fieldset className="space-y-1.5"><legend className="mb-1 text-xs font-medium">{t("level")}</legend>
              {(["index", "full"] as const).map((l) => <Choice key={l} name="level" on={level === l} title={t(`levels.${l}.name`)} {...(l === "index" && { mark: t("recommended") })} note={levelNote(l)} onChoose={() => setLevel(l)} />)}
            </fieldset>
            {hasAccount && <Check checked={!ownPassword} onChange={(e) => setOwnPassword(!e.target.checked)}>{t("useMine")}</Check>}
          </>
        )}
        {form === "level" && <fieldset className="space-y-1.5"><legend className="sr-only">{t("level")}</legend>{LEVELS.map((l) => <Choice key={l} name="level" on={level === l} title={t(`levels.${l}.name`)} note={levelNote(l)} onChoose={() => setLevel(l)} />)}</fieldset>}
        {lowers && <Field label={t(shared ? "password" : "encryptionPassword")}>{secret(current, setCurrent, "current-password", "lower-password")}</Field>}
        {(setsNew || form === "encrypt") && (
          <div className={setsNew ? "grid gap-2 sm:grid-cols-2" : ""}>
            <Field label={newLabel}>{secret(password, setPassword, usesSignIn ? "current-password" : "new-password", "account-new")}</Field>
            {setsNew && <Field label={t("confirm")}>{secret(again, setAgain, "new-password", "account-again")}</Field>}
          </div>
        )}
        {needsCode && <Field label={t("code")}><Input value={code} placeholder="XXXX-XXXX" spellCheck={false} onChange={(e) => setCode(e.target.value)} className="font-mono" /><Note className="font-normal">{t("codeNote")}</Note></Field>}
        {form === "encrypt" && <Check checked={keep} onChange={(e) => setKeep(e.target.checked)} className="items-start [&>input]:mt-0.5"><span>{t("remember")}<span className="block text-muted">{t("rememberOff")}</span></span></Check>}
        {form === "password" && (
          <div className="text-xs"><p className="font-medium">{t("changes.title")}</p>
            <ul className="mt-1 list-disc space-y-0.5 pl-5"><li>{t("changes.signIn")}</li>{shared && <li>{t("changes.encryption")}</li>}<li>{t("changes.others")}</li></ul>
          </div>
        )}
        {form === "startOver" && (
          <>
            {reset && <Facts rows={[
              [t("startOver.files"), format.size(reset.bytes)], [t("startOver.reindexed"), reset.reindex.map(label).join(", ") || t("none")],
              ...(reset.drives ? [[t("startOver.drives"), t("startOver.drivesLost", { count: reset.drives })] as const] : []),
              [t("startOver.lost"), reset.history_lost ? t("startOver.lostFiles", { count: reset.history_lost }) : t("none")], [t("startOver.repositories"), t("startOver.untouched")],
            ]} />}
            <Callout>{t("startOver.only")}</Callout>
            <fieldset className="space-y-2"><legend className="mb-1 text-xs font-medium">{t("startOver.which")}</legend>
              <Choice name="files" on={files === "delete"} title={t("startOver.delete")} note={<span className="block">{t("startOver.deleteNote")}</span>} onChoose={() => setFiles("delete")} />
              <Choice name="files" on={files === "aside"} title={t("startOver.aside")} note={<span className="block break-all">{t("startOver.asideNote", { folder: reset?.aside_dir || t("startOver.dataFolder") })}</span>} onChoose={() => setFiles("aside")} />
            </fieldset>
          </>
        )}
        {form === "password" && shared && encryption?.has_recovery && <Note>{t("notes.recoveryWorks")} <button type="button" className="text-link underline" onClick={() => { onClose(); showAccountForm("split"); }}>{t("notes.separate")}</button></Note>}
        {(form === "create" || form === "split" || form === "join" || form === "encrypt" || form === "level" || form === "recovery") && <Note>{t(`notes.${form}`)}</Note>}
        {go.error && <p role="alert" className="text-xs break-words text-danger">{go.error.message}</p>}
      </form>
    </Panel>
  );
}

/** The way in when both the password and the recovery key are lost, in place of the unlock box. */
export const StartOver = ({ onClose }: { onClose: () => void }) => <AccountForm form="startOver" level="index" onClose={onClose} />;
/** `level`: the one chosen to begin with, for the forms that ask. */
export const showAccountForm = (form: Form, level: EncryptionLevel = "index"): void => showPanel((close) => <AccountForm form={form} level={level} onClose={close} />);

const CloseKey = () => {
  const { t } = useTranslation("common");
  return <Button look="primary" onClick={useClosePanel()}>{t("done")}</Button>;
};
/** The only time the key is seen, so nothing closes it by accident. */
function RecoveryKey({ value, note, onClose }: { value: string; note: string; onClose: () => void }) {
  const { t } = useTranslation(["account", "common"]);
  return (
    <Panel id="recovery-key" size="question" title={t("account:key.title")} closeButton={false} mayClose={(aside) => !aside} onClose={onClose} footer={{ end: <CloseKey /> }}>
      <div className="space-y-3 p-4">
        <Input readOnly value={value} aria-label={t("account:key.label")} onFocus={(e) => e.target.select()} className="text-center font-mono" />
        <div className="flex gap-2"><Button onClick={() => copyText(value)}>{t("common:copy")}</Button><Button onClick={() => download("kopialens-recovery-key.txt", t("account:key.file", { key: value }))}>{t("account:key.download")}</Button></div>
        <Callout>{t("account:key.keep")}</Callout>
        {note && <Callout>{note}</Callout>}
      </div>
    </Panel>
  );
}
export const showRecoveryKey = (value: string, note = ""): void => showPanel((close) => <RecoveryKey value={value} note={note} onClose={close} />);
