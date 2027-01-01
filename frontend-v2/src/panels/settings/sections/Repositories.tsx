import { CaretDown, CaretUp, DotsThree } from "@phosphor-icons/react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { useBackupsLine } from "@/actions/backupsLine";
import { api, ApiError } from "@/api/client";
import { appQuery, type Repo } from "@/data/app";
import { queryClient } from "@/data/client";
import { freshnessQuery } from "@/data/freshness";
import { startIndex } from "@/data/indexStatus";
import { writeModeQuery } from "@/data/permissions";
import { addBackblaze, foundBackblazeQuery, kopiaProgramQuery, reloadRepos, savePassword, saveRepo, storageName, whereOf } from "@/data/repoAdmin";
import { isDeveloperCopy } from "@/boot";
import * as format from "@/format/format";
import { UseKeyLink } from "@/panels/recovery/UseKey";
import { showEditRepository, showAddRepository, showRemoveRepository } from "@/panels/repository/open";
import { useSample } from "@/panels/repository/useSample";
import { showWhoRuns } from "@/panels/repository/WhoRuns";
import { savePrefs } from "@/state/prefs";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { DropMenu } from "@/ui/menu/DropMenu";
import { notify, notifyFailure } from "@/ui/notice";
import { Pill } from "@/ui/panel/parts";
import { Bar, Check, Field, Input, Note } from "@/ui/parts";
import { useSaving } from "@/ui/useSaving";
import { SetButton } from "../controls";

type FullRepo = Repo & { kopia_readonly?: boolean; counts_as_backup?: boolean };

function IndexedLine({ repo }: { repo: Repo }): ReactNode {
  const { t } = useTranslation("repos");
  const { data: f } = useQuery({ ...freshnessQuery, select: (s) => s.repos.find((x) => x.repo === repo.id) });
  if (repo.kind === "backblaze") return t("line.backblaze");
  if (repo.sample) return t("line.sample");
  if (repo.via_server) return t("line.server");
  if (!f) return "";
  return f.running ? t("line.indexing") : f.error ? t("line.failed") : f.last_index ? t("line.indexed", { when: format.ago(f.last_index) }) : t("line.never");
}

function BackupsLine({ repo }: { repo: string }) {
  const { t } = useTranslation("repos");
  const line = useBackupsLine(repo);
  if (!line) return null;
  return (
    <p data-testid="repo-backups" className="flex flex-wrap items-center gap-x-2 text-xs text-muted">
      <span title={line.tip} className={cn(line.tone === "danger" && "text-danger", line.tone === "warn" && "text-warn")}>{line.text}</span>
      <button type="button" className="tap underline hover:text-fg" onClick={() => showWhoRuns(repo)}>{t("change")}</button>
    </p>
  );
}

/** What to do about a repository kopia can't reach: its password again, or a new connection file. */
function Repair({ repo, check, onFixed }: { repo: Repo; check: { error: string; missing_config?: boolean; reconnect?: { keys: { key: string; label: string }[] } }; onFixed: () => void }) {
  const { t } = useTranslation(["repos", "connect"]);
  const [password, setPassword] = useState("");
  const [keys, setKeys] = useState<Record<string, string>>({});
  const missing = !!check.missing_config;
  const asked = missing ? check.reconnect?.keys ?? [] : [];
  const fix = useMutation({
    mutationFn: () => (missing ? api.post("/api/setup/repos/{repo}/reconnect", { password, keys }, { path: { repo: repo.id } }) : savePassword(repo.id, password)),
    onSuccess: () => { notify(t(missing ? "repos:repair.connected" : "repos:repair.saved", { name: repo.name })); setPassword(""); onFixed(); },
  });
  return (
    <form className="space-y-2 pl-8 phone:pl-0" onSubmit={(e) => { e.preventDefault(); if (password) fix.mutate(); }}>
      <p role="alert" className="text-xs break-words text-danger">{fix.error?.message ?? check.error}</p>
      <div className="flex flex-wrap items-end gap-2">
        {asked.map(({ key, label }) => <Field key={key} label={label} className="min-w-48 flex-1"><Input type="password" value={keys[key] ?? ""} onChange={(e) => setKeys((all) => ({ ...all, [key]: e.target.value }))} /></Field>)}
        <Field label={t("connect:password")} className="min-w-48 flex-1"><Input type="password" value={password} onChange={(e) => setPassword(e.target.value)} /></Field>
        <Button type="submit" className="h-[2.125rem]" disabled={!password || fix.isPending}>{t(missing ? "repos:repair.connect" : "repos:repair.save")}</Button>
      </div>
      <Note>{t(!missing ? "repos:repair.passwordNote" : asked.length ? "repos:repair.keysNote" : "repos:repair.fileNote")}</Note>
      <UseKeyLink repo={repo.id} name={repo.name} isRemote={repo.storage?.type !== "filesystem"} onFound={setPassword} />
    </form>
  );
}

function ReadOnlySwitch({ repo }: { repo: FullRepo }) {
  const { t } = useTranslation("repos");
  const change = useMutation({
    mutationFn: async (on: boolean) => {
      const send = (shared_ok: boolean) => api.post("/api/setup/repos/{repo}/readonly", { on, shared_ok }, { path: { repo: repo.id } });
      try { await send(false); } catch (error) {
        const app = error instanceof ApiError && error.status === 409 ? error.data.shared_with : undefined;
        if (!app) throw error;
        if (!await ask({ title: t("readOnly.sharedTitle", { app: String(app) }), body: t("readOnly.sharedBody", { app: String(app) }), confirm: t("readOnly.confirm"), danger: true })) return;
        await send(true);
      }
      notify(t(on ? "readOnly.on" : "readOnly.off", { name: repo.name }));
    },
    onError: notifyFailure,
    onSettled: () => Promise.all([reloadRepos(), queryClient.invalidateQueries({ queryKey: writeModeQuery.queryKey })]),
  });
  const { shown, busy, choose } = useSaving(!!repo.kopia_readonly, change.mutateAsync);
  return (
    <Check checked={shown} disabled={busy} data-testid={`read-only-${repo.id}`} onChange={(e) => choose(e.target.checked)} className="pl-8 phone:pl-0">
      <span>{t("readOnly.label")} <span className="text-muted">· {t("readOnly.note")}</span></span>
    </Check>
  );
}

/** Whether the Excluded tab takes files in it as backed up. Only test repositories need it off. */
const CountsSwitch = ({ repo }: { repo: FullRepo }) => {
  const { t } = useTranslation("repos");
  const { shown, busy, choose } = useSaving(!!repo.counts_as_backup, (on) => saveRepo(repo.id, { counts_as_backup: on }).catch(notifyFailure));
  return (
    <Check checked={shown} disabled={busy} data-testid={`counts-${repo.id}`} onChange={(e) => choose(e.target.checked)} className="pl-8 phone:pl-0">
      <span>{t("counts.label")} <span className="text-muted">· {t("counts.note")}</span></span>
    </Check>
  );
};

function RepoCard({ repo, first, last, onMove }: { repo: FullRepo; first: boolean; last: boolean; onMove: (by: -1 | 1) => void }) {
  const { t } = useTranslation("repos");
  const isBackblaze = repo.kind === "backblaze";
  const check = useMutation({ mutationFn: () => api.post("/api/setup/probe", { repo: repo.id }) });
  const index = useMutation({ mutationFn: () => startIndex(repo.id), onSuccess: () => notify(t("indexing", { name: repo.name })), onError: notifyFailure });
  const server = !!repo.via_server || repo.storage?.type === "server";
  const pill = check.isPending ? <Pill>{t("checking")}</Pill> : server ? <Pill tone="warn">{t("browseOnly")}</Pill> : check.data?.ok ? <Pill tone="ok">{t("connected")}</Pill> : check.data || check.error ? <Pill tone="danger">{t("cantConnect")}</Pill> : null;
  const where = repo.sample ? t("madeHere") : isBackblaze ? "Backblaze" : [storageName(repo.storage?.type), whereOf(repo.storage?.type ?? "", repo.storage?.config)].filter(Boolean).join(" · ");
  const tools: { id: string; name: string; danger?: boolean; run: () => void }[] = [
    ...(isBackblaze || repo.demo ? [] : [{ id: "check", name: t("check"), run: () => check.mutate() }]),
    ...(isBackblaze || server || repo.demo ? [] : [{ id: "index", name: t("index"), run: () => index.mutate() }]),
    { id: "edit", name: t("edit.button"), run: () => showEditRepository(repo) },
    { id: "remove", name: t("remove.button"), danger: true, run: () => showRemoveRepository(repo) },
  ];
  const failed = check.error ? { error: check.error.message } : check.data && !check.data.ok ? check.data : null;
  return (
    <li className="space-y-2 rounded-md border border-bd p-3" data-testid={`repo-${repo.id}`}>
      <div className="flex items-start gap-3">
        <div className="-my-1 flex flex-col">
          {([[-1, CaretUp, "moveUp", first], [1, CaretDown, "moveDown", last]] as const).map(([by, Icon, name, off]) => (
            <button key={name} type="button" disabled={off} title={t(name)} aria-label={t(name)} onClick={() => onMove(by)} className="tap grid size-5 place-items-center text-muted hover:text-fg disabled:opacity-30 touch:h-11 touch:w-9"><Icon size={13} /></button>
          ))}
        </div>
        <div className="min-w-0 flex-1 space-y-0.5">
          <p className="flex flex-wrap items-center gap-2"><span className="max-w-full truncate font-medium" translate="no">{repo.name}</span>{repo.short_name && <span className="text-xs text-muted" translate="no">{repo.short_name}</span>}{pill}</p>
          <p className="truncate text-xs text-muted" title={where}>{where}</p>
          <p className="text-xs text-muted"><IndexedLine repo={repo} /></p>
          {!isBackblaze && <BackupsLine repo={repo.id} />}
        </div>
        <div className="hidden shrink-0 gap-1.5 @min-[36rem]:flex">{tools.map(({ id, name, danger, run }) => <Button key={id} look={danger ? "danger-line" : "normal"} data-testid={`${id}-${repo.id}`} onClick={run}>{name}</Button>)}</div>
        <div className="shrink-0 @min-[36rem]:hidden"><DropMenu align="end" entries={tools.map(({ id, name, danger, run }) => ({ id, label: name, run, ...(danger && { danger }) }))} button={<Button look="quiet" aria-label={t("actions", { name: repo.name })} className="w-(--ctl-h) px-0"><DotsThree size={18} weight="bold" /></Button>} /></div>
      </div>
      {failed && <Repair repo={repo} check={failed} onFixed={() => check.mutate()} />}
      {!isBackblaze && isDeveloperCopy() && <CountsSwitch repo={repo} />}
      {!isBackblaze && !repo.demo && <ReadOnlySwitch repo={repo} />}
    </li>
  );
}

/** Which kopia KopiaLens runs, and choosing another. */
function KopiaProgram() {
  const { t } = useTranslation(["repos", "common"]);
  const { data: kopia } = useQuery(kopiaProgramQuery);
  const [path, setPath] = useState<string | null>(null);
  const save = useMutation({
    mutationFn: (next: string) => api.post("/api/setup/kopia", { path: next.trim() }),
    onSuccess: () => { setPath(null); notify(t("repos:edit.saved")); void queryClient.invalidateQueries({ queryKey: kopiaProgramQuery.queryKey }); },
    onError: notifyFailure,
  });
  const from = ["bundled", "setting", "environment", "PATH", "install location", "KopiaUI"].find((s) => s === kopia?.source);
  const fit = kopia?.compat === "older" ? t("repos:kopia.older", { minimum: kopia.minimum ?? "" }) : kopia?.compat === "behind" ? t("repos:kopia.behind", { tested: kopia.tested }) : kopia?.compat === "newer" ? t("repos:kopia.newer", { tested: kopia.tested }) : "";
  const line = !kopia ? "" : !kopia.available ? t("repos:kopia.missing") : [kopia.version ? `kopia ${kopia.version}` : "kopia", from ? t(`repos:kopia.from.${from}` as "repos:kopia.from.PATH") : kopia.source, fit].filter(Boolean).join(" · ");
  return (
    <div className="border-t border-bd pt-3">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <span className="font-medium">{t("repos:kopia.title")}</span>
        <span className="flex items-center gap-3"><span className={cn("text-xs", kopia && !kopia.available ? "text-danger" : "text-muted")}>{line}</span><SetButton onClick={() => setPath(kopia?.path ?? "")}>{t("repos:change")}</SetButton></span>
      </div>
      {kopia?.path && <Note className="mt-1 break-all">{kopia.path}</Note>}
      {path !== null && (
        <form className="mt-2 space-y-2" onSubmit={(e) => { e.preventDefault(); save.mutate(path); }}>
          <Field label={t("repos:kopia.path")}><Input value={path} spellCheck={false} onChange={(e) => setPath(e.target.value)} /></Field>
          <div className="flex justify-end gap-2"><Button onClick={() => save.mutate("")}>{t("repos:kopia.find")}</Button><Button onClick={() => setPath(null)}>{t("common:cancel")}</Button><Button type="submit" look="primary" disabled={save.isPending}>{t("repos:edit.save")}</Button></div>
        </form>
      )}
    </div>
  );
}

export function Repositories() {
  const { t } = useTranslation("repos");
  const { data: repos = [] } = useQuery({ ...appQuery, select: (s) => s.repos });
  const { data: backblaze } = useQuery(foundBackblazeQuery);
  const { add: sample, step } = useSample((repo) => notify(t("sample.added", { name: repo.name })));
  const add = useMutation({ mutationFn: () => addBackblaze(), onSuccess: () => notify(t("backblaze.added")), onError: notifyFailure });
  const hasSample = repos.some((r) => r.sample);
  const move = (at: number, by: -1 | 1) => {
    const order = repos.map((r) => r.id);
    const [moved] = order.splice(at, 1);
    if (moved === undefined) return;
    order.splice(at + by, 0, moved);
    queryClient.setQueryData(appQuery.queryKey, (s) => s && { ...s, repos: order.flatMap((id) => s.repos.find((r) => r.id === id) ?? []) });
    void savePrefs({ repo_order: order }).catch(notifyFailure);
  };
  const setUp = async () => {
    if (!await ask({ title: t("setup.title"), body: t("setup.body"), ...(hasSample && { note: t("setup.sample") }), confirm: t("setup.confirm") })) return;
    await api.post("/api/onboarding/restart").then(() => location.reload(), notifyFailure);
  };
  return (
    <>
      <div className="flex flex-wrap items-center gap-2">
        <Note className="min-w-0 flex-1 phone:flex-none phone:basis-full">{t("order")}</Note>
        {!hasSample && (sample.isPending ? <span className="flex items-center gap-2 text-xs text-muted"><span className="w-24"><Bar value={null} label={step} /></span>{step}</span>
          : <SetButton title={t("sample.tip")} data-testid="add-sample" onClick={() => sample.mutate()}>{t("sample.button")}</SetButton>)}
        <SetButton look="primary" data-testid="add-repository" onClick={showAddRepository}>{t("add.button")}</SetButton>
      </div>
      <ul className="@container space-y-3">{repos.map((repo, i) => <RepoCard key={repo.id} repo={repo as FullRepo} first={i === 0} last={i === repos.length - 1} onMove={(by) => move(i, by)} />)}</ul>
      {backblaze?.found && !backblaze.added && (
        <div className="flex items-center gap-3 rounded-md border border-dashed border-bd p-3" data-testid="backblaze-found">
          <div className="min-w-0 flex-1"><p className="font-medium">Backblaze Personal Backup</p><p className="text-xs text-muted">{backblaze.this_computer ? t("backblaze.here", { count: backblaze.drives }) : t("backblaze.from", { computer: backblaze.computer, count: backblaze.drives })}</p></div>
          <SetButton disabled={add.isPending} onClick={() => add.mutate()}>{t(add.isPending ? "backblaze.adding" : "backblaze.add")}</SetButton>
        </div>
      )}
      <div className="border-t border-bd pt-3">
        <div className="flex items-center justify-between gap-3"><span className="font-medium">{t("setup.label")}</span><SetButton data-testid="run-setup" onClick={() => void setUp()}>{t("setup.button")}</SetButton></div>
        <Note className="mt-1">{t("setup.note")}</Note>
      </div>
      <KopiaProgram />
    </>
  );
}
