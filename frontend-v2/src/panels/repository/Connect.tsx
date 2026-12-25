import { useMutation, useQuery } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { appQuery, type Repo } from "@/data/app";
import { queryClient } from "@/data/client";
import { addBackblaze, attach, attachedQuery, connectionsQuery, contentsQuery, foundBackblazeQuery, type FoundConnection, forgetRepo, reloadRepos, savePassword, saveRepo, sizeRange, storageName, timeRange, whereOf } from "@/data/repoAdmin";
import * as format from "@/format/format";
import { showDocs } from "@/panels/help/openDocs";
import { i18next } from "@/text/i18n";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { notifyFailure } from "@/ui/notice";
import { Pill, Section } from "@/ui/panel/parts";
import { Field, Input, Note } from "@/ui/parts";
import { ConnectForm, type Mode, type Start, useNewName } from "./ConnectForm";

/** Takes a repository that was just added out again; true once it is. */
export async function removeAdded(repo: Repo): Promise<boolean> {
  if (!await ask({ title: i18next.t("connect:remove.title", { name: repo.name }), body: i18next.t("connect:remove.body"), confirm: i18next.t("connect:remove.confirm") })) return false;
  const { source } = repo as { source?: string };
  return forgetRepo(repo.id, source === "connected" || source === "created").then(() => { void reloadRepos(); return true; }, (e) => { notifyFailure(e); return false; });
}

/** What a repository that was just added turned out to hold, and what it is called. */
function Added({ repo, onRemoved }: { repo: Repo; onRemoved: () => void }) {
  const { t } = useTranslation(["connect", "common"]);
  const isBackblaze = repo.kind === "backblaze";
  const { data: backblaze } = useQuery({ ...foundBackblazeQuery, enabled: isBackblaze });
  const contents = useQuery({ ...contentsQuery(repo.id), enabled: !isBackblaze });
  const saved = useQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo.id) }).data ?? repo;
  const [password, setPassword] = useState("");
  const unlock = useMutation({ mutationFn: () => savePassword(repo.id, password), onSuccess: () => { setPassword(""); void contents.refetch(); } });
  const type = repo.storage?.type ?? "";
  const where = whereOf(type, repo.storage?.config);
  const what = contents.data;
  const error = unlock.error?.message ?? contents.error?.message;
  const line = isBackblaze ? backblaze?.drives ? t("connect:added.drives", { count: backblaze.drives }) : ""
    : what && [
      t("connect:added.sources", { count: what.sources }) + (what.hosts > 1 ? ` (${t("connect:added.computers", { count: what.hosts })})` : ""),
      t("connect:added.snapshots", { count: what.snapshots, shown: format.count(what.snapshots) }), ...(what.newest ? [t("connect:added.newest", { when: format.ago(what.newest) })] : []),
    ].join(" · ");
  const estimate = what?.estimate && !repo.via_server && !repo.sample && what.snapshots > 0
    && [t("connect:added.estimate", { time: timeRange(what.estimate.seconds), size: sizeRange(what.estimate.bytes) }), ...(type && type !== "filesystem" ? [t("connect:added.cloud")] : [])].join(" ");
  const remove = async () => { if (await removeAdded(saved)) onRemoved(); };
  const rename = (change: { name?: string; short_name?: string }) => void saveRepo(repo.id, change).catch(notifyFailure);
  const done = isBackblaze || !!what;
  return (
    <div data-testid={`added-${repo.id}`} className={cn("space-y-2 rounded-md border p-3", error ? "border-warn-bd" : "border-ok-bd")}>
      <div className="flex items-start gap-2">
        <Pill tone={error ? "warn" : done ? "ok" : undefined}>{t(error ? "connect:added.attention" : done ? repo.sample ? "connect:added.ready" : "connect:added.connected" : "connect:added.checking")}</Pill>
        <span className="min-w-0 flex-1 truncate text-xs text-muted" title={where}>
          {repo.sample ? t("connect:madeHere") : isBackblaze ? backblaze?.this_computer === false ? t("connect:backblaze.on", { computer: backblaze.computer }) : t("connect:backblaze.here") : [storageName(type), where].filter(Boolean).join(" · ")}
        </span>
        <Button look="quiet" className="h-5.5" onClick={() => void remove()}>{t("connect:remove.button")}</Button>
      </div>
      {line && <p className="text-xs">{line}</p>}
      {estimate && <Note>{estimate}</Note>}
      {what && !what.snapshots && <Note>{t("connect:added.empty")}</Note>}
      {error && (
        <form className="space-y-2" onSubmit={(e) => { e.preventDefault(); if (password) unlock.mutate(); }}>
          <p className="text-xs break-words text-warn">{error}</p>
          <div className="flex flex-wrap items-end gap-2">
            <Field label={t("connect:password")} className="min-w-48 flex-1"><Input type="password" value={password} onChange={(e) => setPassword(e.target.value)} /></Field>
            <Button type="submit" className="h-[2.125rem]" disabled={!password || unlock.isPending}>{t(unlock.isPending ? "connect:added.checking" : "common:tryAgain")}</Button>
          </div>
          <Note>{t("connect:added.passwordNote")}</Note>
        </form>
      )}
      <div className="grid grid-cols-[1fr_9rem] gap-2">
        <Field label={t("connect:name")}><Input key={saved.name} defaultValue={saved.name} onBlur={(e) => { const name = e.target.value.trim(); if (name && name !== saved.name) rename({ name }); }} /></Field>
        <Field label={<span title={t("connect:shortNameTip")}>{t("connect:shortName")} <span className="font-normal text-muted">{t("connect:optional")}</span></span>}>
          <Input key={saved.short_name} defaultValue={saved.short_name ?? ""} maxLength={12} onBlur={(e) => { const name = e.target.value.trim(); if (name !== (saved.short_name ?? "")) rename({ short_name: name }); }} />
        </Field>
      </div>
    </div>
  );
}

function BackblazeElsewhere() {
  const { t } = useTranslation("connect");
  const [open, setOpen] = useState(false);
  const [path, setPath] = useState("");
  const use = useMutation({ mutationFn: () => api.post("/api/setup/backblaze/folder", { path: path.trim() }), onSuccess: (found) => queryClient.setQueryData(foundBackblazeQuery.queryKey, found) });
  if (!open) return <button type="button" className="tap text-xs text-link hover:underline" onClick={() => setOpen(true)}>{t("backblaze.elsewhere")}</button>;
  return (
    <Section title={t("backblaze.elsewhereTitle")}>
      <Note>{t("backblaze.elsewhereNote")}</Note>
      <form className="flex flex-wrap items-end gap-2" onSubmit={(e) => { e.preventDefault(); if (path.trim()) use.mutate(); }}>
        <Field label={t("backblaze.folder")} className="min-w-64 flex-1"><Input value={path} spellCheck={false} placeholder={t("backblaze.folderHint", { example: "\\\\OTHER-PC\\bzdata" })} onChange={(e) => setPath(e.target.value)} /></Field>
        <Button type="submit" className="h-[2.125rem]" disabled={!path.trim() || use.isPending}>{t(use.isPending ? "checking" : "backblaze.use")}</Button>
      </form>
      {use.error && <p className="text-xs break-words text-warn">{use.error.message}</p>}
    </Section>
  );
}

const Guide = ({ children }: { children?: ReactNode }) => <button type="button" className="text-link underline" onClick={() => showDocs("docker", "folders")}>{children}</button>;

const Tile = ({ title, note, mark, ...rest }: React.ComponentProps<"button"> & { title: string; note: string; mark?: ReactNode }) => (
  <button type="button" {...rest} className={cn("rounded-md border border-bd p-3 text-left hover:bg-hover", rest.className)}><span className="flex items-center gap-1.5 font-medium">{title}{mark}</span><span className="block text-xs text-muted">{note}</span></button>
);

export interface ConnectProps {
  added: readonly Repo[];
  onAdded: (repo: Repo) => void;
  onRemoved: (repo: Repo) => void;
  /** In setup: Backblaze waits with its index, and someone new to kopia is led to a new repository. */
  setup?: { newcomer: boolean; kopiaMissing: boolean; /** Nothing here is about kopia. */ onlyBackblaze?: boolean };
}

/** Everything about adding repositories: what is on this computer, connecting to one, making one. */
export function Connect({ added, onAdded, onRemoved, setup }: ConnectProps) {
  const { t } = useTranslation("connect");
  const found = useQuery(connectionsQuery);
  const { data: backblaze, refetch: lookAgain, isFetching: isLooking } = useQuery(foundBackblazeQuery);
  const [mode, setMode] = useState<Mode | null>(null);
  const [start, setStart] = useState<Start>();
  const [picked, setPicked] = useState<readonly string[]>([]);
  const [skipBackblaze, setSkipBackblaze] = useState(false);
  const newName = useNewName();
  const works = !setup?.kopiaMissing && !setup?.onlyBackblaze;
  const connections = works ? (found.data?.configs ?? []).filter((c) => !c.in_store) : [];
  const container = found.data?.container;
  const { data: attached, isLoading: isSearching } = useQuery({ ...attachedQuery, enabled: !!container?.attached.length });
  const folders = works ? (attached ?? container)?.folders.filter((f) => !f.in_store) ?? [] : [];
  const offered = !!backblaze?.found && !backblaze.added;
  const wantsBackblaze = offered && !skipBackblaze;
  const count = picked.length + (wantsBackblaze ? 1 : 0);
  const open = (next: Mode, from?: Start) => { setStart(from); setMode(next); };
  const fromVault = (c: FoundConnection) => open("existing", { provider: c.type, fields: c.config, name: "BlinkDisk" });

  const use = useMutation({
    mutationFn: async () => {
      const failed: string[] = [];
      const chosen = connections.filter((c) => picked.includes(c.config_file));
      const vault = chosen.find((c) => c.folder === "blinkdisk");
      if (wantsBackblaze) await addBackblaze(!setup).then(onAdded, (e: Error) => failed.push(`Backblaze: ${e.message}`));
      for (const c of chosen.filter((x) => x !== vault)) {
        try {
          const repo = await attach({ config_file: c.config_file, name: newName(c.type, c.config, c.filename.replace(/\.config$/, ""), c.description) } as Parameters<typeof attach>[0]);
          if (repo) onAdded(repo);
        } catch (e) { failed.push(`${c.filename}: ${(e as Error).message}`); }
      }
      setPicked([]);
      // A vault's password lives in BlinkDisk's own store, so it is asked for.
      if (vault) fromVault(vault);
      if (failed.length) throw new Error(failed.join("\n"));
    },
  });
  const toggle = (file: string) => setPicked((all) => (all.includes(file) ? all.filter((f) => f !== file) : [...all, file]));
  const pickRow = "flex cursor-pointer items-start gap-3 p-3 hover:bg-hover";
  const others = added.some((r) => r.kind !== "backblaze");
  if (found.isPending) return <Note aria-live="polite">{t("looking")}</Note>;
  return (
    <div className="space-y-4 text-sm">
      {added.map((repo) => <Added key={repo.id} repo={repo} onRemoved={() => onRemoved(repo)} />)}
      {(connections.length > 0 || offered || folders.length > 0) && (
        <Section title={t(backblaze?.this_computer === false && !connections.length && !folders.length ? "backblaze.elsewhereTitle" : "found.title")}>
          <div className="divide-y divide-bd rounded-md border border-bd">
            {offered && (
              <label aria-label="Backblaze Personal Backup" className={pickRow} data-testid="connect-backblaze">
                <input type="checkbox" className="mt-0.5" checked={!skipBackblaze} onChange={(e) => setSkipBackblaze(!e.target.checked)} />
                <span className="min-w-0 flex-1"><span className="block font-medium">Backblaze Personal Backup</span>
                  <span className="block text-xs text-muted">{[...(backblaze.this_computer === false ? [t("backblaze.from", { computer: backblaze.computer })] : []), t("added.drives", { count: backblaze.drives }), t("backblaze.what")].join(" · ")}</span></span>
              </label>
            )}
            {folders.map(({ path }) => (
              <div key={path} className="flex items-start gap-3 p-3" data-testid="connect-folder">
                <span className="min-w-0 flex-1"><span className="block truncate font-medium" title={path}>{path}</span><span className="block text-xs text-muted">{storageName("filesystem")} · {t("found.needsPassword")}</span></span>
                <Button onClick={() => open("existing", { provider: "filesystem", fields: { path } })}>{t("found.connect")}</Button>
              </div>
            ))}
            {connections.map((c) => {
              const where = whereOf(c.type, c.config);
              const vault = c.folder === "blinkdisk";
              return (
                <label key={c.config_file} aria-label={where || c.filename} className={pickRow}>
                  <input type="checkbox" className="mt-0.5" checked={picked.includes(c.config_file)} onChange={() => toggle(c.config_file)} />
                  <span className="min-w-0 flex-1">
                    <span className="block truncate font-medium">{vault ? t("found.vault") : c.description.trim() || where || c.filename}</span>
                    <span className="block truncate text-xs text-muted" title={where}>{[storageName(c.type), where, ...(c.kopiaui ? [t("found.kopiaui")] : []), ...(vault ? [t("found.vaultPassword")] : [])].filter(Boolean).join(" · ")}</span>
                    {!vault && <span className="block truncate text-(length:--fs-xs) text-faint">{c.filename}</span>}
                    {c.type === "server" && <span className="mt-1 block text-xs text-warn">{t("found.server")}</span>}
                  </span>
                </label>
              );
            })}
          </div>
          {(connections.length > 0 || offered) && <div><Button look="primary" data-testid="connect-use" disabled={!count || use.isPending} onClick={() => use.mutate()}>{use.isPending ? t("existing.busy") : setup?.onlyBackblaze ? t("backblaze.use") : t("found.use", { count: Math.max(1, count) })}</Button></div>}
          {use.error && <p role="alert" className="text-xs break-words whitespace-pre-line text-danger">{use.error.message}</p>}
        </Section>
      )}
      {!mode && works && (
        <Section title={t(connections.length || folders.length || others || isSearching ? "another.title" : "another.none")}>
          {isSearching && <Note aria-live="polite">{t("lookingInside")}</Note>}
          <div className="grid gap-2 sm:grid-cols-2">
            <Tile title={t("existing.tile")} note={t("existing.note")} data-testid="connect-existing" onClick={() => open("existing")} />
            <Tile title={t("create.title")} note={t("create.note")} data-testid="connect-create" className={cn(setup?.newcomer && "order-first")} mark={setup?.newcomer && <Pill tone="ok">{t("recommended")}</Pill>} onClick={() => open("create")} />
          </div>
          {container?.docker && !container.attached.length && !connections.length && !others && (
            <Note data-testid="connect-no-folder"><Trans t={t} i18nKey="docker" components={{ code: <code translate="no" />, guide: <Guide /> }} /></Note>
          )}
        </Section>
      )}
      {!mode && backblaze?.blocked && !backblaze.added && (
        <Section title="Backblaze Personal Backup">
          <p className="text-xs">{backblaze.host_mac ? t("backblaze.blockedMac") : t("backblaze.blocked", { path: backblaze.blocked_path })}</p>
          <div><Button disabled={isLooking} onClick={() => void lookAgain()}>{t(isLooking ? "checking" : "backblaze.again")}</Button></div>
        </Section>
      )}
      {!mode && backblaze && !backblaze.found && !backblaze.added && !backblaze.blocked && <BackblazeElsewhere />}
      {mode && <ConnectForm mode={mode} start={start} onCancel={() => setMode(null)} onAdded={(repo) => { setMode(null); onAdded(repo); }} />}
    </div>
  );
}
