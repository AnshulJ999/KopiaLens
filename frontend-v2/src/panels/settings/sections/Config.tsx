import { useMutation, useQuery } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { Level } from "@/actions/action";
import { api, importFile } from "@/api/client";
import type { Answer } from "@/api/schema";
import { appUrl } from "@/boot";
import * as format from "@/format/format";
import { Button } from "@/ui/Button";
import { ask } from "@/ui/confirm/confirm";
import { notify, notifyFailure, notifyWarning } from "@/ui/notice";
import { List, ListRow } from "@/ui/panel/parts";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Callout, Check, Note } from "@/ui/parts";
import { SetButton } from "../controls";
import { type ConfigCopy, configCopiesQuery, configPlanQuery, reloadConfigCopies } from "../data";
import { RESET_TOGETHER } from "../fields";
import { useNames } from "../names";
import { restartNow } from "../restart";
import { sayReset } from "../sayReset";
import { resetSettings, useChanged } from "../values";
import { Line } from "./Account";

const GROUPS = ["settings", "repos", "accounts", "keys"] as const;
type Group = (typeof GROUPS)[number];
const isGroup = (g: string): g is Group => GROUPS.includes(g as Group);
type Plan = Answer<"/api/config-backups/{backup_id}/preview", "get">;
type Item = Plan["items"][number];
/** A file that was read, with what taking it over would change. */
interface Import { token: string; groups: string[]; plan: Plan; exported_at?: string | number; version?: string }
const KINDS = ["change", "weekly", "upgrade", "manual", "safety"] as const;

function useKind(): (copy: ConfigCopy) => string {
  const { t } = useTranslation("config");
  return ({ kind, note }) => {
    if (kind === "safety" && /import/.test(note ?? "")) return t("kinds.import");
    const known = KINDS.find((k) => k === kind);
    return known ? t(`kinds.${known}`) : kind ?? "";
  };
}

/** What an item of the plan is called, and what it goes from and to. */
function useItem() {
  const { t } = useTranslation(["config", "actions"]);
  const { labelOf } = useNames();
  const words = (key: string) => { const last = (key.split(".").at(-1) ?? key).replaceAll("_", " "); return last.charAt(0).toUpperCase() + last.slice(1); };
  const named = (key: string) => labelOf(key.replace(/^(kopialens|backblaze)\./, "")) || t(`config:names.${key.replaceAll(".", "_")}` as "config:names.last_repo", { defaultValue: words(key) });
  const value = (v: unknown, key: string): string => {
    if (v === null || v === undefined || v === "") return t("config:standard");
    if (/write_mode$/.test(key) && typeof v === "string") return t(`actions:level.${v as Level}`);
    if (typeof v === "boolean") return t(v ? "config:on" : "config:off");
    if (Array.isArray(v)) return v.length ? v.join(", ") : t("config:none");
    return typeof v === "object" ? JSON.stringify(v) : String(v);
  };
  const name = (i: Item): string => {
    if (i.kind === "setting") return named(i.label);
    if (i.kind === "repo-added") return t("config:adds", { name: i.label });
    if (i.kind === "repo-removed") return t("config:removes", { name: i.label });
    if (i.kind === "repo-field") return `${i.repo_name ?? ""}: ${t(`config:repoFields.${i.label}` as "config:repoFields.name", { defaultValue: i.label })}`;
    return i.label;
  };
  const change = (i: Item): string | readonly [string, string] => {
    if (i.id === "ui_state") return t("config:tables", { count: Number(i.backup) || 0 });
    if (i.id === "keys") return t("config:keysReplaced");
    if (i.kind === "repo-added" || i.kind === "repo-removed") return "";
    return [value(i.now, i.label), value(i.backup, i.label)];
  };
  return { name, change };
}

const Leave = ({ children, primary }: { children: string; primary?: boolean }) => <Button look={primary ? "primary" : "normal"} onClick={useClosePanel()}>{children}</Button>;

/** Puts a copy of the settings back, or takes over an exported file. Shows every change first. */
function PutBack({ copy, file, onClose }: { copy?: ConfigCopy; file?: Import; onClose: () => void }) {
  const { t } = useTranslation(["config", "common"]);
  const kindOf = useKind();
  const item = useItem();
  const { data: read, error: planError } = useQuery({ ...configPlanQuery(copy?.id ?? ""), enabled: !!copy });
  const plan = file?.plan ?? read;
  const offered = GROUPS.filter((g) => (copy?.groups ?? file?.groups ?? []).includes(g));
  const [groups, setGroups] = useState<readonly Group[]>(offered.filter((g) => g === "settings" || g === "repos"));
  // What decides who gets in or what may change stays as it is unless it is unticked.
  const [taken, setTaken] = useState<readonly string[]>([]);
  const [restartError, setRestartError] = useState("");
  const isKept = (i: Item) => !!i.risky && !taken.includes(i.id);
  const items = (plan?.items ?? []).filter((i) => isGroup(i.group) && groups.includes(i.group));
  const parts = ([["settings", items.filter((i) => i.kind === "setting" || i.id === "ui_state")], ["repositories", items.filter((i) => i.kind.startsWith("repo"))], ["accounts", items.filter((i) => i.id === "accounts" || i.id === "keys")]] as const).filter(([, list]) => list.length);
  const count = parts.reduce((n, [, list]) => n + list.length, 0);
  const kept = items.filter(isKept).length;
  const go = useMutation({
    mutationFn: async () => {
      const body = { groups: [...groups], keep: (plan?.risky ?? []).filter((id) => !taken.includes(id)) };
      if (copy) await api.post("/api/config-backups/{backup_id}/restore", body, { path: { backup_id: copy.id } });
      else await api.post("/api/config-backups/import/apply", { ...body, token: file?.token ?? "" });
    },
    onSuccess: () => void reloadConfigCopies(),
  });
  const way = copy ? "restore" : "import";
  const restart = () => void restartNow().then((ok) => { if (ok) onClose(); else setRestartError(t("config:done.byService")); }, (e: Error) => setRestartError(e.message));
  if (go.isSuccess) {
    return (
      <Panel id="config-restore" size="question" title={t(`config:${way}.done`)} onClose={onClose} footer={{ end: <><Leave>{t("config:done.later")}</Leave><Button look="primary" onClick={restart}>{t("config:done.restart")}</Button></> }}>
        <div className="space-y-2 p-4 text-xs"><p>{t(`config:${way}.restart`, { what: groups.map((g) => t(`config:groups.${g}`)).join(", ") })}</p>{restartError && <p className="text-danger">{restartError}</p>}</div>
      </Panel>
    );
  }
  return (
    <Panel id="config-restore" size="medium" title={copy ? t("config:restore.title", { when: format.moment(copy.at ?? 0) }) : t("config:import.title")} onClose={onClose}
      subtitle={copy ? [kindOf(copy), ...(copy.app_version ? [`KopiaLens ${copy.app_version}`] : [])].join(" · ") : [t("config:import.exported", { when: format.moment(file?.exported_at ?? 0) }), ...(file?.version ? [`KopiaLens ${file.version}`] : [])].join(" · ")}
      footer={{ end: <><Leave>{t("common:cancel")}</Leave><Button look="primary" data-testid="config-go" disabled={go.isPending || !groups.length} onClick={() => go.mutate()}>{t(go.isPending ? `config:${way}.busy` : `config:${way}.go`)}</Button></> }}>
      <div className="space-y-3 p-4">
        <div className="space-y-2">
          {offered.map((g) => (
            <div key={g}><Check checked={groups.includes(g)} onChange={(e) => setGroups((all) => (e.target.checked ? [...all, g] : all.filter((x) => x !== g)))} className="font-medium">{t(`config:groups.${g}`)}</Check>
              {(g === "accounts" || g === "keys") && groups.includes(g) && <Note className="ml-6 text-warn">{t(`config:groupNotes.${g}`)}</Note>}</div>
          ))}
        </div>
        <div className="space-y-2" data-testid="config-changes">
          <p className="flex items-baseline gap-2"><span className="text-xs font-medium">{t("config:changes")}</span>{plan && <span className="text-(length:--fs-xs) text-muted">{[t("config:changeCount", { count }), ...(kept ? [t("config:keptCount", { count: kept })] : [])].join(", ")}</span>}</p>
          {planError ? <p className="text-xs text-danger">{planError.message}</p> : !plan ? <Note aria-live="polite">{t("config:working")}</Note> : !count && <Note>{t("config:same")}</Note>}
          {parts.map(([part, list]) => (
            <div key={part}><Note className="mb-1">{t(`config:parts.${part}`)}</Note>
              <List className="max-h-64">
                {list.map((i) => {
                  const change = item.change(i);
                  return (
                    <ListRow key={i.id} className={isKept(i) ? "opacity-60" : ""}>
                      <span className="w-52 shrink-0 truncate phone:w-32" title={i.label}>{item.name(i)}</span>
                      {typeof change === "string" ? <span className="min-w-0 flex-1 truncate text-muted">{change}</span>
                        : <span className="min-w-0 flex-1 truncate" title={change.join(" → ")}><s className="text-muted">{change[0]}</s><span className="text-faint"> → </span><span className="font-medium">{change[1]}</span></span>}
                      {i.risky && <Check checked={isKept(i)} title={t("config:keepTip")} onChange={(e) => setTaken((all) => (e.target.checked ? all.filter((id) => id !== i.id) : [...all, i.id]))} className="shrink-0 gap-1 text-(length:--fs-xs)">{t("config:keep")}</Check>}
                    </ListRow>
                  );
                })}
              </List>
            </div>
          ))}
          {!!plan?.risky.length && <Note>{t("config:riskyNote")}</Note>}
        </div>
        <Note>{t("config:undo")}</Note>
        {go.error && <p role="alert" className="text-xs text-danger">{go.error.message}</p>}
      </div>
    </Panel>
  );
}

export function Config() {
  const { t } = useTranslation(["config", "settings", "common"]);
  const { data, error, refetch } = useQuery(configCopiesQuery);
  const kindOf = useKind();
  const { labelOf, standardOf } = useNames();
  const [accounts, setAccounts] = useState(false);
  const [keys, setKeys] = useState(false);
  const picker = useRef<HTMLInputElement>(null);
  const changed = useChanged(RESET_TOGETHER);
  const back = useMutation({ mutationFn: () => api.post("/api/config-backups"), onSuccess: () => { notify(t("config:copies.made")); void reloadConfigCopies(); }, onError: notifyFailure });
  const read = useMutation({ mutationFn: (file: File) => importFile("/api/config-backups/import", file) as Promise<Import>, onSuccess: (file) => showPanel((close) => <PutBack file={file} onClose={close} />), onError: notifyFailure });
  const resetAll = async () => {
    const facts = changed.slice(0, 12).map((key) => [labelOf(key), standardOf(key)] as const);
    const more = changed.length - facts.length;
    if (!await ask({ title: t("settings:reset.all", { count: changed.length }), body: t("settings:reset.allThese"), facts: more > 0 ? [...facts, ["", t("settings:reset.more", { count: more })]] : facts, confirm: t("settings:reset.confirm", { count: changed.length }) })) return;
    try { await api.post("/api/config-backups"); } catch (e) { return notifyWarning(t("settings:reset.noCopy", { reason: (e as Error).message })); }
    sayReset(await resetSettings(changed));
    void reloadConfigCopies();
  };
  const groups = ["settings", "repos", ...(accounts ? ["accounts"] : []), ...(keys ? ["keys"] : [])].join(",");
  return (
    <>
      <Line name={t("config:copies.title")} note={t("config:copies.note")}><SetButton data-testid="config-backup" disabled={back.isPending} onClick={() => back.mutate()}>{t(back.isPending ? "config:copies.busy" : "config:copies.now")}</SetButton></Line>
      {!data && (error ? <Callout className="flex items-center gap-3"><span className="flex-1">{t("config:copies.failed")}</span><Button onClick={() => void refetch()}>{t("common:tryAgain")}</Button></Callout> : <Note aria-live="polite">{t("common:loading")}</Note>)}
      {data && !data.backups.length && <Note>{t("config:copies.none")}</Note>}
      {!!data?.backups.length && (
        <ul className="max-h-72 divide-y divide-bd-soft overflow-y-auto rounded-md border border-bd">
          {data.backups.map((b) => (
            <li key={b.id} className="flex items-center gap-3 px-3 py-2 text-xs">
              <div className="min-w-0 flex-1"><p>{format.moment(b.at ?? 0)} <span className="text-muted">· {kindOf(b)}</span></p>
                <p className="truncate text-muted" title={b.files.join(", ")}>{[GROUPS.filter((g) => b.groups.includes(g)).map((g) => t(`config:groups.${g}`)).join(", "), format.size(b.size), ...(b.app_version ? [`KopiaLens ${b.app_version}`] : [])].join(" · ")}</p></div>
              <Button onClick={() => showPanel((close) => <PutBack copy={b} onClose={close} />)}>{t("config:restore.button")}</Button>
            </li>
          ))}
        </ul>
      )}
      <div className="border-t border-bd pt-4">
        <Line name={t("config:export.title")} note={t("config:export.note")}><a href={appUrl(`/api/config-backups/export?groups=${groups}`)} download className="inline-flex h-8 items-center rounded-md border border-bd bg-surface px-3 text-(length:--fs-md) hover:bg-hover">{t("config:export.button")}</a></Line>
        <Check checked={accounts} onChange={(e) => setAccounts(e.target.checked)} className="mt-2">{t("config:export.accounts")}</Check><Check checked={keys} onChange={(e) => setKeys(e.target.checked)} className="mt-1">{t("config:export.keys")}</Check>
        {(accounts || keys) && <Note className="mt-1 text-warn">{t("config:export.private")}</Note>}
      </div>
      <Line name={t("config:import.label")} note={t("config:import.note")}>
        <SetButton disabled={read.isPending} onClick={() => picker.current?.click()}>{t(read.isPending ? "config:import.reading" : "config:import.button")}</SetButton>
        <input ref={picker} type="file" accept=".zip,application/zip" hidden onChange={(e) => { const file = e.target.files?.[0]; e.target.value = ""; if (file) read.mutate(file); }} />
      </Line>
      <div className="border-t border-bd pt-4">
        <Line name={t("settings:reset.label")} note={t("settings:reset.note")}><SetButton data-testid="reset-all" disabled={!changed.length} title={changed.length ? undefined : t("settings:search.noneChanged")} onClick={() => void resetAll()}>{t("settings:reset.allButton")}</SetButton></Line>
      </div>
    </>
  );
}
