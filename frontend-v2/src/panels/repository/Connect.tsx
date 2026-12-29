import { useMutation, useQuery } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import { appQuery, type Repo } from "@/data/app";
import { contentsQuery, foundBackblazeQuery, forgetRepo, reloadRepos, savePassword, saveRepo, sizeRange, storageName, timeRange, whereOf } from "@/data/repoAdmin";
import * as format from "@/format/format";
import { showDocs } from "@/panels/help/openDocs";
import { UseKeyLink } from "@/panels/recovery/UseKey";
import { i18next } from "@/text/i18n";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { notifyFailure } from "@/ui/notice";
import { Pill, Section } from "@/ui/panel/parts";
import { Field, Input, Note } from "@/ui/parts";
import { ConnectForm, type Mode, type Start } from "./ConnectForm";
import { BackblazeMissing, type ForSetup, FoundList, useFound } from "./Found";

/** Takes a repository that was just added out again; true once it is. */
export async function removeAdded(repo: Repo): Promise<boolean> {
  if (!await ask({ title: i18next.t("connect:remove.title", { name: repo.name }), body: i18next.t("connect:remove.body"), confirm: i18next.t("connect:remove.confirm") })) return false;
  const { source } = repo as { source?: string };
  return forgetRepo(repo.id, source === "connected" || source === "created").then(() => { void reloadRepos(); return true; }, (e) => { notifyFailure(e); return false; });
}

/** What a repository that was just added turned out to hold, and what it is called. */
export function Added({ repo, onRemoved }: { repo: Repo; onRemoved: () => void }) {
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
          <UseKeyLink repo={repo.id} name={saved.name} isRemote={type !== "filesystem"} onFound={setPassword} />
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

const Guide = ({ children }: { children?: ReactNode }) => <button type="button" className="text-link underline" onClick={() => showDocs("docker", "folders")}>{children}</button>;
/** A container sees only the folders that were attached to it. */
export function NoFolderAttached() {
  const { t } = useTranslation("connect");
  return <Note data-testid="connect-no-folder"><Trans t={t} i18nKey="docker" components={{ code: <code translate="no" />, guide: <Guide /> }} /></Note>;
}

const Tile = ({ title, note, mark, ...rest }: React.ComponentProps<"button"> & { title: string; note: string; mark?: ReactNode }) => (
  <button type="button" {...rest} className={cn("rounded-md border border-bd p-3 text-left hover:bg-hover", rest.className)}><span className="flex items-center gap-1.5 font-medium">{title}{mark}</span><span className="block text-xs text-muted">{note}</span></button>
);

interface ConnectProps {
  added: readonly Repo[];
  onAdded: (repo: Repo) => void;
  onRemoved: (repo: Repo) => void;
  setup?: ForSetup;
}

/** Everything about adding repositories: what is on this computer, connecting to one, making one. */
export function Connect({ added, onAdded, onRemoved, setup }: ConnectProps) {
  const { t } = useTranslation("connect");
  const [mode, setMode] = useState<Mode | null>(null);
  const [start, setStart] = useState<Start>();
  const open = (next: Mode, from?: Start) => { setStart(from); setMode(next); };
  const found = useFound({ onAdded, onAsk: (from) => open("existing", from), setup });
  const use = useMutation({ mutationFn: found.addTicked });
  const { connections, folders, backblaze, offered, isSearching, container, works, count } = found;
  const others = added.some((r) => r.kind !== "backblaze");
  if (found.isPending) return <Note aria-live="polite">{t("looking")}</Note>;
  return (
    <div className="space-y-4 text-sm">
      {added.map((repo) => <Added key={repo.id} repo={repo} onRemoved={() => onRemoved(repo)} />)}
      {found.hasAny && (
        <Section title={t(backblaze?.this_computer === false && !connections.length && !folders.length ? "backblaze.elsewhereTitle" : "found.title")}>
          <FoundList found={found} />
          {(connections.length > 0 || offered) && <div><Button look="primary" data-testid="connect-use" disabled={!count || use.isPending} onClick={() => use.mutate()}>{use.isPending ? t("existing.busy") : setup?.onlyBackblaze ? t("backblaze.add") : t("found.use", { count: Math.max(1, count) })}</Button></div>}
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
          {container?.docker && !container.attached.length && !connections.length && !others && <NoFolderAttached />}
        </Section>
      )}
      {!mode && <BackblazeMissing />}
      {mode && <ConnectForm mode={mode} start={start} onCancel={() => setMode(null)} onAdded={(repo) => { setMode(null); onAdded(repo); }} />}
    </div>
  );
}

