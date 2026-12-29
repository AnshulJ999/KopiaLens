import { useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { Answer } from "@/api/schema";
import { appQuery, type Repo } from "@/data/app";
import { connect, type Provider, providersQuery, storageName, whereOf } from "@/data/repoAdmin";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { UseKeyLink } from "@/panels/recovery/UseKey";
import { pickFolder } from "@/ui/pickFolder";
import { Callout, Check, Chips, Field, Input, Note } from "@/ui/parts";
import { SELECT } from "./look";

export type Mode = "existing" | "create";
/** What is known already: a folder that was found, or a vault to connect to. */
export interface Start { provider: string; fields: Record<string, unknown>; name?: string }
type Offer = Answer<"/api/setup/providers", "get">;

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
        : field.kind === "path" ? <FolderInput {...text} onChange={onChange} />
          : <Input {...text} {...(field.kind === "password" && { autoComplete: "new-password" })} type={field.kind === "password" ? "password" : field.kind === "int" ? "number" : "text"} onChange={(e) => onChange(e.target.value)} className="font-normal" />}
      {help && <Note className="font-normal">{help}</Note>}
    </Field>
  );
}

/** A folder of the computer KopiaLens runs on, typed or picked. */
export function FolderInput({ value, onChange, ...rest }: Omit<React.ComponentProps<"input">, "value" | "onChange"> & { value: string; onChange: (path: string) => void }) {
  const { t } = useTranslation("connect");
  return (
    <span className="flex gap-2">
      <Input spellCheck={false} {...rest} value={value} onChange={(e) => onChange(e.target.value)} data-testid="connect-path" className="font-normal" />
      <Button title={t("browseTip")} className="h-[2.125rem] phone:h-10" onClick={(e) => { e.preventDefault(); void pickFolder(value).then((path) => { if (path) onChange(path); }); }}>{t("browse")}</Button>
    </span>
  );
}

const FORMATS = ["encryption", "block_hash", "object_splitter", "ecc_overhead_percent", "format_version"] as const;
const NUMBERS: ReadonlySet<string> = new Set(["ecc_overhead_percent", "format_version"]);

/** Everything that is filled in about a repository, and the way to send it. What draws it is up to the page. */
export function useConnection({ mode, start, about }: { mode: Mode; start?: Start | undefined; about: Offer }) {
  const { t } = useTranslation("connect");
  const offered = about.providers.filter((p) => (mode === "create" ? p.can_create : p.key !== "token"));
  const first = offered.find((p) => p.key === start?.provider) ?? offered[0];
  const [key, setKey] = useState(first?.key ?? "");
  const provider = offered.find((p) => p.key === key);
  const [fields, setFields] = useState<Fields>(() => emptyFields(first, start?.fields));
  const [password, setPassword] = useState("");
  const [again, setAgain] = useState("");
  const [name, setName] = useState(start?.name ?? "");
  const [place, setPlace] = useState<string>(about.config_location);
  const [folder, setFolder] = useState("");
  const [format, setFormat] = useState<Record<string, string>>({});
  const newName = useNewName();
  const creating = mode === "create";
  return {
    mode, about, offered, key, provider, fields, password, again, name, place, folder, format, setPassword, setAgain, setName, setPlace, setFolder, setFormat,
    set: (field: string, value: string | boolean) => setFields((all) => ({ ...all, [field]: value })),
    choose: (next: string) => { setKey(next); setFields(emptyFields(offered.find((p) => p.key === next))); },
    /** `more`: fields the page asks for in its own way. `usual`: what it is called when nobody names it. Null when the user took it back. */
    send: async (more: Record<string, unknown> = {}, usual = ""): Promise<Repo | null> => {
      if (!provider) return null;
      if (creating && provider.password && password !== again) throw new Error(t("passwordsDiffer"));
      const given = { ...filled(provider, fields), ...more };
      const { path, bucket, prefix, host, url, container, remote_path: remotePath, folder_id: folderID } = given;
      const options = Object.fromEntries(Object.entries(format).filter(([k, v]) => v !== about.format_choices[k]?.[0]).map(([k, v]) => [k, NUMBERS.has(k) ? Number(v) : v]));
      return connect(creating ? "create" : "connect", {
        provider: provider.key, fields: given, password, name: name.trim() || newName(provider.key === "azure" ? "azureBlob" : provider.key, { path, bucket, prefix, host, url, container, remotePath, folderID }, provider.label, usual),
        config_location: place, config_folder: folder.trim(), ...(creating && { options }),
      });
    },
  };
}
type Connection = ReturnType<typeof useConnection>;

const shown = ({ provider, mode }: Connection, advanced: boolean) => (provider?.fields ?? []).filter((f) => !!f.advanced === advanced && !f.identity && !(f.connect_only && mode === "create"));
const Several = ({ c, fields }: { c: Connection; fields: readonly ProviderField[] }) =>
  fields.map((f) => <FieldInput key={c.key + f.key} field={f} mode={c.mode} value={c.fields[f.key]} onChange={(value) => c.set(f.key, value)} />);

/** What this kind of storage can't do without. */
export const Basics = ({ c }: { c: Connection }) => <div className="grid gap-2 @md:grid-cols-2"><Several c={c} fields={shown(c, false)} /></div>;

/** The name the backups are made under. */
export function Identity({ c }: { c: Connection }) {
  const { t } = useTranslation("connect");
  const fields = (c.provider?.fields ?? []).filter((f) => f.identity);
  if (!fields.length) return null;
  return (
    <div data-testid="connect-identity" className="space-y-1">
      <p className="text-xs font-medium">{t("as.title")} <span className="font-normal text-muted">{t("optional")}</span></p>
      <div className="grid gap-2 @md:grid-cols-2">
        {fields.map((f) => (
          <Field key={f.key} quiet label={t(f.identity === "username" ? "as.user" : "as.computer")}>
            <Input value={String(c.fields[f.key] ?? "")} placeholder={f.placeholder} spellCheck={false} onChange={(e) => c.set(f.key, e.target.value)} />
          </Field>
        ))}
      </div>
      <Note>{t(c.key === "server" ? "as.server" : c.mode === "create" ? "as.create" : "as.existing")}</Note>
    </div>
  );
}

/** The file kopia keeps the connection in. */
export function KeptIn({ c }: { c: Connection }) {
  const { t } = useTranslation("connect");
  return (
    <div className="grid gap-2 @md:grid-cols-2">
      <Field label={<span title={t("file.tip")}>{t("file.title")}</span>}>
        <select value={c.place} onChange={(e) => c.setPlace(e.target.value)} className={SELECT}>
          <option value="data">{t("file.data")}</option>{c.about.kopia_folder_ok && <option value="kopia">{t("file.kopia")}</option>}<option value="folder">{t("file.folder")}</option>
        </select>
      </Field>
      {c.place === "folder" && <Field label={t("file.which")}><Input value={c.folder} spellCheck={false} onChange={(e) => c.setFolder(e.target.value)} className="font-normal" /></Field>}
      {c.place === "kopia" && <Note className="text-warn @md:col-span-2">{t("file.shared")}</Note>}
    </div>
  );
}

export const hasSeldom = (c: Connection): boolean => c.mode === "create" || shown(c, true).length > 0;
/** What is seldom needed about the storage, and for a new repository how kopia writes it. */
export function Seldom({ c }: { c: Connection }) {
  const { t } = useTranslation("connect");
  const { format, about } = c;
  const nameOf = (what: string, value: string): string => (what === "ecc_overhead_percent" ? (value === "0" ? t("format.off") : t("format.extra", { percent: value }))
    : what === "format_version" ? (value === "0" ? t("format.latest") : t("format.version", { version: value })) : value);
  return (
    <>
      <div className="mt-2 grid gap-x-3 gap-y-2.5 @md:grid-cols-2"><Several c={c} fields={shown(c, true)} /></div>
      {c.mode === "create" && (
        <div className="mt-3 space-y-2" data-testid="connect-format">
          <p className="font-medium">{t("format.title")} <span className="font-normal text-muted">· {t("format.fixed")}</span></p>
          <div className="grid gap-x-3 gap-y-2.5 @md:grid-cols-2">
            {FORMATS.map((what) => (
              <Field key={what} label={t(`format.names.${what}`)}>
                <select value={format[what] ?? about.format_choices[what]?.[0]} onChange={(e) => c.setFormat((all) => ({ ...all, [what]: e.target.value }))} className={SELECT}>
                  {(about.format_choices[what] ?? []).map((v, i) => <option key={v} value={v}>{i ? nameOf(what, v) : t("format.standard", { name: nameOf(what, v) })}</option>)}
                </select>
                <Note className="font-normal">{t(`format.notes.${what}`)}</Note>
              </Field>
            ))}
          </div>
        </div>
      )}
    </>
  );
}

/** The repository's password, twice for a new one. */
export function Passwords({ c, focus, children }: { c: Connection; focus?: boolean; /** What is said about it. */ children: React.ReactNode }) {
  const { t } = useTranslation("connect");
  const creating = c.mode === "create";
  return (
    <div className={cn("grid gap-2", creating && "@md:grid-cols-2")}>
      <Field label={t("password")}><Input type="password" value={c.password} ref={(box) => { if (focus) box?.focus(); }} data-testid="connect-password" onChange={(e) => c.setPassword(e.target.value)} /></Field>
      {creating && <Field label={t("confirmPassword")}><Input type="password" value={c.again} data-testid="connect-again" onChange={(e) => c.setAgain(e.target.value)} /></Field>}
      <div className={cn("space-y-1", creating && "@md:col-span-2")}>{children}{!creating && c.key !== "server" && <UseKeyLink isRemote={c.key !== "filesystem"} folder={c.key === "filesystem" ? String(c.fields.path ?? "").trim() : undefined} onFound={c.setPassword} />}</div>
    </div>
  );
}

export function Name({ c }: { c: Connection }) {
  const { t } = useTranslation("connect");
  return <Field label={<span>{t("name")} <span className="font-normal text-muted">{t("optional")}</span></span>}><Input value={c.name} onChange={(e) => c.setName(e.target.value)} className="font-normal" /></Field>;
}

interface FormProps { mode: Mode; start?: Start | undefined; onAdded: (repo: Repo) => void; onCancel: () => void }

/** Connecting to a repository that exists, or making a new one. */
export function ConnectForm(props: FormProps) {
  const { data } = useQuery(providersQuery);
  return data ? <Form key={props.mode} {...props} about={data} /> : null;
}

function Form({ mode, start, about, onAdded, onCancel }: FormProps & { about: Offer }) {
  const { t } = useTranslation(["connect", "common"]);
  const c = useConnection({ mode, start, about });
  const [browsing, setBrowsing] = useState(false);
  const send = useMutation({ mutationFn: () => c.send(), onSuccess: (repo) => { if (repo) onAdded(repo); } });
  const { provider } = c;
  if (!provider) return null;
  const creating = mode === "create";
  const throughServer = provider.key === "server";
  const choose = (next: string) => { c.choose(next); setBrowsing(false); send.reset(); };
  return (
    <form data-testid="connect-form" className="@container space-y-3 rounded-md border border-bd p-3" onSubmit={(e) => { e.preventDefault(); send.mutate(); }}>
      <div className="flex items-center gap-2"><h3 className="flex-1 font-medium">{t(creating ? "connect:create.title" : "connect:existing.title")}</h3><Button look="quiet" onClick={onCancel}>{t("common:cancel")}</Button></div>
      <div>
        <p className="mb-1 text-xs font-medium">{t("connect:storageType")}</p>
        <Chips label={t("connect:storageType")} value={c.key} choices={c.offered.map((p) => ({ id: p.key, label: p.label }))} onChoose={choose} />
        <Note className="mt-1">{provider.summary}</Note>
      </div>
      {throughServer && !browsing ? (
        <>
          <Callout>{t("connect:server.note")}</Callout>
          <div className="flex flex-wrap gap-2"><Button onClick={() => choose("filesystem")}>{t("connect:server.direct")}</Button><Button onClick={() => setBrowsing(true)}>{t("connect:server.browse")}</Button></div>
        </>
      ) : (
        <>
          <Basics c={c} />
          <Identity c={c} />
          <KeptIn c={c} />
          {hasSeldom(c) && (
            <details className="text-xs">
              <summary className="cursor-pointer text-muted select-none">{t("connect:advanced.title")}</summary>
              <Note className="mt-1">{t("connect:advanced.note")}</Note>
              <Seldom c={c} />
            </details>
          )}
          {provider.password && <Passwords c={c} focus={!!start}><Note>{t(throughServer ? "connect:passwordServer" : creating ? "connect:passwordCreate" : "connect:passwordExisting")}</Note></Passwords>}
          <Name c={c} />
          <div className="flex items-center gap-3">
            <p role="alert" className="min-w-0 flex-1 text-xs break-words text-danger">{send.error?.message}</p>
            <Button type="submit" look="primary" disabled={send.isPending} data-testid="connect-go">{t(send.isPending ? creating ? "connect:create.busy" : "connect:existing.busy" : creating ? "connect:create.go" : "connect:existing.go")}</Button>
          </div>
        </>
      )}
    </form>
  );
}
