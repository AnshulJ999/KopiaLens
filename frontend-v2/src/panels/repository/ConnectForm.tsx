import { useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { appQuery, type Repo } from "@/data/app";
import { connect, type Provider, providersQuery, storageName, whereOf } from "@/data/repoAdmin";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { pickFolder } from "@/ui/pickFolder";
import { Callout, Check, Chips, Field, Input, Note } from "@/ui/parts";
import { SELECT } from "./look";

export type Mode = "existing" | "create";
/** What is known already: a folder that was found, or a vault to connect to. */
export interface Start { provider: string; fields: Record<string, unknown>; name?: string }

type Fields = Record<string, string | boolean>;
type ProviderField = Provider["fields"][number];
const emptyFields = (provider: Provider | undefined, given: Record<string, unknown> = {}): Fields =>
  Object.fromEntries((provider?.fields ?? []).map((f) => {
    const value = given[f.key] !== undefined && given[f.key] !== "***" ? given[f.key] : f.default;
    return [f.key, f.kind === "bool" ? !!value : String(value ?? "")];
  }));

/** Only what was filled in, and what differs from kopia's own choice. */
function filled(provider: Provider, fields: Fields): Record<string, unknown> {
  return Object.fromEntries(provider.fields.flatMap((f): [string, unknown][] => {
    const value = fields[f.key];
    if (f.kind === "bool") return value !== !!f.default ? [[f.key, value]] : [];
    if (value === "" || value === undefined) return [];
    return [[f.key, f.kind === "int" ? Number(value) : value]];
  }));
}

/** A name for a repository that wasn't given one: what it is and where, and a number when that is taken. */
export function useNewName(): (type: string, config: Record<string, unknown>, fallback: string, description?: string) => string {
  const { t } = useTranslation("connect");
  const { data: repos = [] } = useQuery({ ...appQuery, select: (s) => s.repos });
  return (type, config, fallback, description = "") => {
    const where = whereOf(type, config);
    const kind = type === "filesystem" ? t(/^[\\/]{2}/.test(where) ? "networkFolder" : "localFolder") : storageName(type);
    const base = description.trim() || (where ? `${kind} (${where})` : fallback || kind);
    const taken = new Set(repos.map((r) => r.name));
    let name = base;
    for (let i = 2; taken.has(name); i++) name = `${base} ${i}`;
    return name;
  };
}

function FieldInput({ field, value, mode, onChange }: { field: ProviderField; value: string | boolean | undefined; mode: Mode; onChange: (value: string | boolean) => void }) {
  const { t } = useTranslation("connect");
  const help = mode === "create" && field.help_create ? field.help_create : field.help;
  const warn = mode === "create" && field.warn_create ? field.warn_create : field.warn;
  if (field.kind === "bool") {
    return (
      <Check checked={!!value} onChange={(e) => onChange(e.target.checked)} className="items-start @md:col-span-2 [&>input]:mt-0.5">
        <span><span className="font-medium">{field.label}</span>{help && <span className="block text-muted">{help}</span>}{warn && !!value && <span className="block text-warn">{warn}</span>}</span>
      </Check>
    );
  }
  const text = { value: String(value ?? ""), placeholder: field.placeholder || undefined, spellCheck: false, autoComplete: "off" } as const;
  const optional = !field.required && !field.advanced && <span className="font-normal text-muted"> {t("optional")}</span>;
  return (
    <Field label={<span>{field.label}{optional}</span>} className={cn(field.kind === "lines" && "@md:col-span-2")}>
      {field.kind === "lines"
        ? <textarea rows={3} {...text} onChange={(e) => onChange(e.target.value)} className="rounded-md border border-bd bg-surface2 p-2 font-mono font-normal" />
        : field.kind === "path" ? (
          <span className="flex gap-2">
            <Input {...text} onChange={(e) => onChange(e.target.value)} data-testid="connect-path" className="font-normal" />
            <Button title={t("browseTip")} className="h-[2.125rem] phone:h-10" onClick={(e) => { e.preventDefault(); void pickFolder(String(value ?? "")).then((path) => { if (path) onChange(path); }); }}>{t("browse")}</Button>
          </span>
        ) : <Input {...text} type={field.kind === "password" ? "password" : field.kind === "int" ? "number" : "text"} onChange={(e) => onChange(e.target.value)} className="font-normal" />}
      {help && <Note className="font-normal">{help}</Note>}
    </Field>
  );
}

const FORMATS = ["encryption", "block_hash", "object_splitter", "ecc_overhead_percent", "format_version"] as const;
const NUMBERS: ReadonlySet<string> = new Set(["ecc_overhead_percent", "format_version"]);

/** Connecting to a repository that exists, or making a new one. */
export function ConnectForm({ mode, start, onAdded, onCancel }: { mode: Mode; start?: Start | undefined; onAdded: (repo: Repo) => void; onCancel: () => void }) {
  const { data } = useQuery(providersQuery);
  if (!data) return null;
  const offered = data.providers.filter((p) => (mode === "create" ? p.can_create : p.key !== "token"));
  return <Form key={mode} mode={mode} start={start} offered={offered} about={data} onAdded={onAdded} onCancel={onCancel} />;
}

function Form({ mode, start, offered, about, onAdded, onCancel }: {
  mode: Mode; start: Start | undefined; offered: readonly Provider[]; about: { config_location: string; kopia_folder_ok: boolean; format_choices: Record<string, string[]> }; onAdded: (repo: Repo) => void; onCancel: () => void;
}) {
  const { t } = useTranslation(["connect", "common"]);
  const first = offered.find((p) => p.key === start?.provider) ?? offered[0];
  const [key, setKey] = useState(first?.key ?? "");
  const provider = offered.find((p) => p.key === key);
  const [fields, setFields] = useState<Fields>(() => emptyFields(first, start?.fields));
  const [browsing, setBrowsing] = useState(false);
  const [password, setPassword] = useState("");
  const [again, setAgain] = useState("");
  const [name, setName] = useState(start?.name ?? "");
  const [place, setPlace] = useState(about.config_location);
  const [folder, setFolder] = useState("");
  const [format, setFormat] = useState<Record<string, string>>({});
  const newName = useNewName();
  const creating = mode === "create";
  const choose = (next: string) => { setKey(next); setBrowsing(false); setFields(emptyFields(offered.find((p) => p.key === next))); send.reset(); };
  const send = useMutation({
    mutationFn: async () => {
      if (!provider) return null;
      if (creating && provider.password && password !== again) throw new Error(t("connect:passwordsDiffer"));
      const given = filled(provider, fields);
      const { path, bucket, prefix, host, url, container, remote_path: remotePath, folder_id: folderID } = given;
      const options = Object.fromEntries(Object.entries(format).filter(([k, v]) => v !== about.format_choices[k]?.[0]).map(([k, v]) => [k, NUMBERS.has(k) ? Number(v) : v]));
      return connect(creating ? "create" : "connect", {
        provider: provider.key, fields: given, password, name: name.trim() || newName(provider.key === "azure" ? "azureBlob" : provider.key, { path, bucket, prefix, host, url, container, remotePath, folderID }, provider.label),
        config_location: place, config_folder: folder.trim(), ...(creating && { options }),
      });
    },
    onSuccess: (repo) => { if (repo) onAdded(repo); },
  });
  if (!provider) return null;
  const throughServer = provider.key === "server";
  const shown = (advanced: boolean) => provider.fields.filter((f) => !!f.advanced === advanced && !f.identity && !(f.connect_only && creating));
  const identity = provider.fields.filter((f) => f.identity);
  const field = (f: ProviderField) => <FieldInput key={provider.key + f.key} field={f} mode={mode} value={fields[f.key]} onChange={(value) => setFields((all) => ({ ...all, [f.key]: value }))} />;
  const formatName = (what: string, value: string): string => (what === "ecc_overhead_percent" ? (value === "0" ? t("connect:format.off") : t("connect:format.extra", { percent: value }))
    : what === "format_version" ? (value === "0" ? t("connect:format.latest") : t("connect:format.version", { version: value })) : value);
  return (
    <form data-testid="connect-form" className="@container space-y-3 rounded-md border border-bd p-3" onSubmit={(e) => { e.preventDefault(); send.mutate(); }}>
      <div className="flex items-center gap-2"><h3 className="flex-1 font-medium">{t(creating ? "connect:create.title" : "connect:existing.title")}</h3><Button look="quiet" onClick={onCancel}>{t("common:cancel")}</Button></div>
      <div>
        <p className="mb-1 text-xs font-medium">{t("connect:storageType")}</p>
        <Chips label={t("connect:storageType")} value={key} choices={offered.map((p) => ({ id: p.key, label: p.label }))} onChoose={choose} />
        <Note className="mt-1">{provider.summary}</Note>
      </div>
      {throughServer && !browsing ? (
        <>
          <Callout>{t("connect:server.note")}</Callout>
          <div className="flex flex-wrap gap-2"><Button onClick={() => choose("filesystem")}>{t("connect:server.direct")}</Button><Button onClick={() => setBrowsing(true)}>{t("connect:server.browse")}</Button></div>
        </>
      ) : (
        <>
          <div className="grid gap-2 @md:grid-cols-2">{shown(false).map(field)}</div>
          {identity.length > 0 && (
            <div data-testid="connect-identity" className="space-y-1">
              <p className="text-xs font-medium">{t("connect:as.title")} <span className="font-normal text-muted">{t("connect:optional")}</span></p>
              <div className="grid gap-2 @md:grid-cols-2">
                {identity.map((f) => (
                  <Field key={f.key} quiet label={t(f.identity === "username" ? "connect:as.user" : "connect:as.computer")}>
                    <Input value={String(fields[f.key] ?? "")} placeholder={f.placeholder} spellCheck={false} onChange={(e) => setFields((all) => ({ ...all, [f.key]: e.target.value }))} />
                  </Field>
                ))}
              </div>
              <Note>{t(throughServer ? "connect:as.server" : creating ? "connect:as.create" : "connect:as.existing")}</Note>
            </div>
          )}
          <div className="grid gap-2 @md:grid-cols-2">
            <Field label={<span title={t("connect:file.tip")}>{t("connect:file.title")}</span>}>
              <select value={place} onChange={(e) => setPlace(e.target.value)} className={SELECT}>
                <option value="data">{t("connect:file.data")}</option>{about.kopia_folder_ok && <option value="kopia">{t("connect:file.kopia")}</option>}<option value="folder">{t("connect:file.folder")}</option>
              </select>
            </Field>
            {place === "folder" && <Field label={t("connect:file.which")}><Input value={folder} spellCheck={false} onChange={(e) => setFolder(e.target.value)} className="font-normal" /></Field>}
            {place === "kopia" && <Note className="text-warn @md:col-span-2">{t("connect:file.shared")}</Note>}
          </div>
          {(shown(true).length > 0 || creating) && (
            <details className="text-xs">
              <summary className="cursor-pointer text-muted select-none">{t("connect:advanced.title")}</summary>
              <Note className="mt-1">{t("connect:advanced.note")}</Note>
              <div className="mt-2 grid gap-x-3 gap-y-2.5 @md:grid-cols-2">{shown(true).map(field)}</div>
              {creating && (
                <div className="mt-3 space-y-2" data-testid="connect-format">
                  <p className="font-medium">{t("connect:format.title")} <span className="font-normal text-muted">· {t("connect:format.fixed")}</span></p>
                  <div className="grid gap-x-3 gap-y-2.5 @md:grid-cols-2">
                    {FORMATS.map((what) => (
                      <Field key={what} label={t(`connect:format.names.${what}`)}>
                        <select value={format[what] ?? about.format_choices[what]?.[0]} onChange={(e) => setFormat((all) => ({ ...all, [what]: e.target.value }))} className={SELECT}>
                          {(about.format_choices[what] ?? []).map((v, i) => <option key={v} value={v}>{i ? formatName(what, v) : t("connect:format.standard", { name: formatName(what, v) })}</option>)}
                        </select>
                        <Note className="font-normal">{t(`connect:format.notes.${what}`)}</Note>
                      </Field>
                    ))}
                  </div>
                </div>
              )}
            </details>
          )}
          {provider.password && (
            <div className={cn("grid gap-2", creating && "@md:grid-cols-2")}>
              <Field label={t("connect:password")}><Input type="password" value={password} ref={(box) => { if (start) box?.focus(); }} data-testid="connect-password" autoComplete={creating ? "new-password" : "off"} onChange={(e) => setPassword(e.target.value)} /></Field>
              {creating && <Field label={t("connect:confirmPassword")}><Input type="password" value={again} autoComplete="new-password" onChange={(e) => setAgain(e.target.value)} /></Field>}
              <Note className={cn(creating && "@md:col-span-2")}>{t(throughServer ? "connect:passwordServer" : creating ? "connect:passwordCreate" : "connect:passwordExisting")}</Note>
            </div>
          )}
          <Field label={<span>{t("connect:name")} <span className="font-normal text-muted">{t("connect:optional")}</span></span>}><Input value={name} onChange={(e) => setName(e.target.value)} className="font-normal" /></Field>
          <div className="flex items-center gap-3">
            <p role="alert" className="min-w-0 flex-1 text-xs break-words text-danger">{send.error?.message}</p>
            <Button type="submit" look="primary" disabled={send.isPending} data-testid="connect-go">{t(send.isPending ? creating ? "connect:create.busy" : "connect:existing.busy" : creating ? "connect:create.go" : "connect:existing.go")}</Button>
          </div>
        </>
      )}
    </form>
  );
}
