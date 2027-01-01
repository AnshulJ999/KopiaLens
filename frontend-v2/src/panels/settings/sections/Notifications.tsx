import { useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useOpenPlace } from "@/address/place";
import { api } from "@/api/client";
import { appQuery } from "@/data/app";
import { savePrefs, usePref } from "@/state/prefs";
import { Button } from "@/ui/Button";
import { ask } from "@/ui/confirm/confirm";
import { notify, notifyFailure } from "@/ui/notice";
import { List, ListRow } from "@/ui/panel/parts";
import { Field, Input, Note } from "@/ui/parts";
import { Select, SetButton } from "../controls";
import { type Profiles, profilesQuery, reloadProfiles } from "../data";
import { NeedsKopia } from "./NeedsKopia";

interface Hook { url: string; format: string; level: string; headers: string[] }
const lines = (text: string) => text.split("\n").map((l) => l.trim()).filter(Boolean);
const AREA = "w-full rounded-md border border-bd bg-surface2 p-2 font-mono text-xs font-normal phone:text-base";

/** KopiaLens's own messages, sent to one address. */
function Webhook() {
  const { t } = useTranslation(["notifications", "settings"]);
  const saved = usePref("notify_webhook") as Partial<Hook> | undefined;
  const [hook, setHook] = useState({ url: saved?.url ?? "", format: saved?.format === "json" ? "json" : "text", level: saved?.level ?? "warn", headers: (saved?.headers ?? []).join("\n") });
  const set = (change: Partial<typeof hook>) => setHook((h) => ({ ...h, ...change }));
  const save = () => savePrefs({ notify_webhook: { ...hook, url: hook.url.trim(), headers: lines(hook.headers) } });
  const test = useMutation({ mutationFn: async () => { await save(); await api.post("/api/notify/webhook/test"); }, onSuccess: () => notify(t("notifications:tested")), onError: notifyFailure });
  return (
    <div className="space-y-2">
      <h3 className="font-medium">{t("notifications:ours.title")}</h3><Note>{t("notifications:ours.note")}</Note>
      <Field label={t("notifications:ours.address")}><Input type="url" value={hook.url} placeholder="https://ntfy.sh/my-backups" data-testid="webhook-url" onChange={(e) => set({ url: e.target.value })} className="font-mono" /></Field>
      <div className="flex flex-wrap gap-3">
        <Field label={t("notifications:format")}><Select value={hook.format} onChange={(e) => set({ format: e.target.value })}><option value="text">{t("notifications:formats.txt")}</option><option value="json">JSON</option></Select></Field>
        <Field label={t("notifications:send")}><Select value={hook.level} onChange={(e) => set({ level: e.target.value })}>{(["error", "warn", "info"] as const).map((l) => <option key={l} value={l}>{t(`notifications:levels.${l}`)}</option>)}</Select></Field>
      </div>
      <Field label={t("notifications:headers")}><textarea rows={2} value={hook.headers} placeholder="Authorization: Bearer tk_…" spellCheck={false} onChange={(e) => set({ headers: e.target.value })} className={AREA} /></Field>
      <div className="flex gap-2">
        <SetButton onClick={() => void save().then(() => notify(t("settings:saved.plain")), notifyFailure)}>{t("settings:save")}</SetButton>
        <SetButton disabled={!hook.url.trim() || test.isPending} onClick={() => test.mutate()}>{t(test.isPending ? "notifications:sending" : "notifications:test")}</SetButton>
      </div>
    </div>
  );
}

const FIELDS = {
  email: [["smtpServer", "smtp.example.com"], ["smtpPort", "587"], ["smtpUsername", ""], ["smtpPassword", ""], ["from", "backups@example.com"], ["to", "me@example.com"], ["cc", ""]],
  pushover: [["appToken", ""], ["userKey", ""]],
  webhook: [["endpoint", "https://ntfy.sh/my-backups"]],
} as const;
type Kind = keyof typeof FIELDS;
const SECRET: ReadonlySet<string> = new Set(["smtpPassword", "appToken", "userKey"]);
const SEVERITY = { "-100": "verbose", "-10": "success", 0: "report", 10: "warning", 20: "error" } as const;
const severityOf = (n: number) => SEVERITY[String(n) as unknown as keyof typeof SEVERITY] ?? "report";
type Profile = Profiles[number];

function ProfileForm({ repo, profile, onDone }: { repo: string; profile: Profile | null; onDone: () => void }) {
  const { t } = useTranslation(["notifications", "settings", "common"]);
  const config = (profile?.config ?? {}) as Record<string, unknown>;
  const textOf = (key: string) => String(config[key] ?? "");
  const [name, setName] = useState(profile?.name ?? "");
  const [kind, setKind] = useState<Kind>((profile?.type as Kind | undefined) ?? "webhook");
  const [level, setLevel] = useState<string>(profile ? severityOf(profile.min_severity) : "warning");
  const [fields, setFields] = useState<Record<string, string>>(() => Object.fromEntries((FIELDS[kind] ?? []).map(([key]) => [key, SECRET.has(key) ? "" : textOf(key)])));
  const [format, setFormat] = useState(textOf("format"));
  const [method, setMethod] = useState(textOf("method") || "POST");
  const [headers, setHeaders] = useState(textOf("headers").trim());
  const save = useMutation({
    mutationFn: (test: boolean) => api.post("/api/notify/profile", {
      repo, name, type: kind, min_severity: level, fields: { ...fields, ...(format && { format }), ...(kind === "webhook" && { method }) }, headers: kind === "webhook" ? headers.split("\n") : [], test,
    } as never),
    onSuccess: (_, test) => { notify(t(test ? "notifications:profile.savedTested" : "notifications:profile.saved")); void reloadProfiles(repo); onDone(); },
  });
  const off = save.isPending || !name.trim();
  return (
    <form data-testid="notify-form" className="space-y-2 rounded-md border border-bd p-3" onSubmit={(e) => { e.preventDefault(); if (!off) save.mutate(false); }}>
      <div className="grid gap-2 sm:grid-cols-3">
        <Field label={t("notifications:profile.name")}><Input value={name} disabled={!!profile} onChange={(e) => setName(e.target.value)} /></Field>
        <Field label={t("notifications:profile.by")}><Select value={kind} disabled={!!profile} onChange={(e) => { setKind(e.target.value as Kind); setFields({}); }}>{(Object.keys(FIELDS) as Kind[]).map((k) => <option key={k} value={k}>{t(`notifications:kinds.${k}`)}</option>)}</Select></Field>
        <Field label={t("notifications:send")}><Select value={level} onChange={(e) => setLevel(e.target.value)}>{(["error", "warning", "report", "success", "verbose"] as const).map((s) => <option key={s} value={s}>{t(`notifications:severity.${s}`)}</option>)}</Select></Field>
      </div>
      <div className="grid gap-2 sm:grid-cols-2">
        {FIELDS[kind].map(([key, hint]) => (
          <Field key={key} label={t(`notifications:fields.${key}`)}>
            <Input type={SECRET.has(key) ? "password" : "text"} value={fields[key] ?? ""} placeholder={SECRET.has(key) && config[`${key}Set`] ? t("notifications:unchanged") : hint} onChange={(e) => setFields((all) => ({ ...all, [key]: e.target.value }))} />
          </Field>
        ))}
        {kind === "webhook" && <Field label={t("notifications:method")}><Select value={method} onChange={(e) => setMethod(e.target.value)}><option>POST</option><option>PUT</option></Select></Field>}
        <Field label={t("notifications:messageFormat")}><Select value={format} onChange={(e) => setFormat(e.target.value)}><option value="">{t("notifications:formats.standard")}</option><option value="html">HTML</option><option value="txt">{t("notifications:formats.txt")}</option></Select></Field>
      </div>
      {kind === "webhook" && <Field label={t("notifications:headers")}><textarea rows={2} value={headers} placeholder="Title: Backup report" spellCheck={false} onChange={(e) => setHeaders(e.target.value)} className={AREA} /></Field>}
      {save.error && <p role="alert" className="text-xs text-danger">{save.error.message}</p>}
      <div className="flex flex-wrap justify-end gap-2">
        <Button onClick={onDone}>{t("common:cancel")}</Button><Button disabled={off} onClick={() => save.mutate(true)}>{t("notifications:profile.saveTest")}</Button><Button type="submit" look="primary" disabled={off}>{t("settings:save")}</Button>
      </div>
    </form>
  );
}

/** kopia's own reports. Their profiles live in the repository, so every kopia app shares them. */
function KopiaProfiles() {
  const { t } = useTranslation(["notifications", "common"]);
  const { data: repos = [] } = useQuery({ ...appQuery, select: (s) => s.repos.filter((r) => r.kind !== "backblaze" && !r.demo) });
  const { repo: open } = useOpenPlace();
  const [chosen, setChosen] = useState<string>();
  const repo = chosen ?? (repos.find((r) => r.id === open) ?? repos[0])?.id ?? "";
  const { data: profiles, error, isPending } = useQuery({ ...profilesQuery(repo), enabled: !!repo });
  const [form, setForm] = useState<Profile | "new" | null>(null);
  const goesTo = ({ type, config }: Profile) => (type === "email" ? String(config.to ?? "") : type === "webhook" ? String(config.endpoint ?? "") : t("notifications:kinds.pushover"));
  const test = (name: string) => void api.post("/api/notify/profile/test", { repo, name }).then(() => notify(t("notifications:tested")), notifyFailure);
  const remove = async (p: Profile) => {
    const agreed = await ask({ title: t("notifications:remove.title", { name: p.name }), facts: [[t("notifications:repository"), repos.find((r) => r.id === repo)?.name ?? ""], [t("notifications:remove.to"), goesTo(p) || p.type]], note: t("notifications:remove.note"), confirm: t("notifications:remove.confirm"), danger: true });
    if (agreed) await api.post("/api/notify/profile/delete", { repo, name: p.name }).then(() => { notify(t("notifications:remove.done")); void reloadProfiles(repo); }, notifyFailure);
  };
  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center gap-2">
        <h3 className="font-medium">{t("notifications:kopia.title")}</h3>
        {repos.length > 1 && <Select value={repo} aria-label={t("notifications:repository")} onChange={(e) => { setChosen(e.target.value); setForm(null); }}>{repos.map((r) => <option key={r.id} value={r.id}>{r.name}</option>)}</Select>}
        <span className="flex-1" />{repo && form === null && <SetButton data-testid="add-profile" onClick={() => setForm("new")}>{t("notifications:profile.add")}</SetButton>}
      </div>
      <Note>{t("notifications:kopia.note")}</Note>
      <NeedsKopia />
      {repo && isPending && <Note aria-live="polite">{t("common:loading")}</Note>}
      {error && <p className="text-xs text-danger">{error.message}</p>}
      {profiles && !profiles.length && form === null && <Note>{t("notifications:kopia.none")}</Note>}
      {!!profiles?.length && (
        <List whole>
          {profiles.map((p) => (
            <ListRow key={p.name} className="flex-wrap">
              <span className="font-medium">{p.name}</span><span className="text-muted">{p.type}</span><span className="min-w-0 flex-1 truncate">{goesTo(p)}</span><span className="text-muted">{t(`notifications:severity.${severityOf(p.min_severity)}`)}</span>
              <Button look="quiet" className="h-5.5" onClick={() => test(p.name)}>{t("notifications:profile.test")}</Button><Button look="quiet" className="h-5.5" onClick={() => setForm(p)}>{t("notifications:profile.edit")}</Button><Button look="quiet" className="h-5.5" onClick={() => void remove(p)}>{t("common:delete")}</Button>
            </ListRow>
          ))}
        </List>
      )}
      {form !== null && <ProfileForm key={form === "new" ? "" : form.name} repo={repo} profile={form === "new" ? null : form} onDone={() => setForm(null)} />}
    </div>
  );
}

export const Notifications = () => <><Webhook /><div className="border-t border-bd-soft pt-4"><KopiaProfiles /></div></>;
