import { useMutation, useQuery } from "@tanstack/react-query";
import { useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { openRepo } from "@/address/view";
import { useOpenPlace } from "@/address/place";
import { api } from "@/api/client";
import { appQuery, type Repo } from "@/data/app";
import { appKey } from "@/data/areas";
import { queryClient } from "@/data/client";
import { forgetRepo, reloadRepos, saveRepo } from "@/data/repoAdmin";
import * as format from "@/format/format";
import { isKeyWanted, recoveryQuery } from "@/data/recovery";
import { showNewKey } from "@/panels/recovery/NewKey";
import { UseKeyLink } from "@/panels/recovery/UseKey";
import { openSettings } from "@/panels/settings/openSettings";
import { Button } from "@/ui/Button";
import { notify, notifyWarning } from "@/ui/notice";

import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Callout, Check, Facts, Field, Input, Note } from "@/ui/parts";
import { dropRepository } from "@/panels/policy/drafts";
import { ask } from "@/ui/confirm/confirm";
import { Connect } from "./Connect";
import { ConnectForm, SendButton } from "./ConnectForm";
import type { Mode, Start } from "./fields";
import { showMoveConnection } from "./open";

const Cancel = ({ word = "cancel" }: { word?: "cancel" | "close" }) => {
  const { t } = useTranslation("common");
  return <Button onClick={useClosePanel()}>{t(word)}</Button>;
};

export function AddRepository({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation(["repos", "connect"]);
  const [added, setAdded] = useState<readonly Repo[]>([]);
  const [at, setAt] = useState<{ mode: Mode; start?: Start | undefined } | null>(null);
  const isTyped = useRef(false);
  const form = useId();
  const go = (next: typeof at) => { isTyped.current = false; setAt(next); };
  /** Asks before keys and passwords that were just filled in are lost. */
  const mayLose = async () => !isTyped.current || !!await ask({ title: t("repos:add.lose"), body: t("repos:add.loseNote"), confirm: t("repos:add.loseGo") });
  const { data: hadNone } = useQuery({ ...appQuery, select: (s) => s.repos.length === added.length });
  const close = async () => {
    onClose();
    if (!added.length) return;
    // The page that was open had nothing to show.
    const end = () => { if (hadNone) location.reload(); };
    const isMade = added.some((r) => (r as { source?: string }).source === "created");
    if (isMade && isKeyWanted(await queryClient.fetchQuery({ ...recoveryQuery, staleTime: 0 }).catch(() => undefined))) return showNewKey({ offered: true }, end);
    if (hadNone) return end();
    notify(added.length === 1 ? t("repos:add.one", { name: added[0]?.name ?? "" }) : t("repos:add.several", { count: added.length }));
  };
  return (
    <Panel id="add-repository" size="medium" title={at ? t(at.mode === "create" ? "connect:create.title" : "connect:existing.title") : t("repos:add.title")} docs="repositories#adding-a-repository" place={at?.mode ?? ""}
      onClose={() => void close()} mayClose={(aside) => (aside && added.length > 0 ? false : mayLose())} {...(at && { onBack: () => void mayLose().then((may) => { if (may) go(null); }) })}
      footer={at ? { end: <><Cancel word={added.length ? "close" : "cancel"} /><SendButton mode={at.mode} form={form} /></> } : { start: added.length > 0 && <Note>{t("repos:add.indexed")}</Note>, end: <CloseAdd done={added.length > 0} /> }}>
      <div className="p-4">
        {at ? <ConnectForm key={at.mode} mode={at.mode} start={at.start} form={form} onTyped={() => { isTyped.current = true; }} onCancel={() => go(null)} onAdded={(repo) => { go(null); setAdded((all) => [...all, repo]); }} />
          : <Connect added={added} onForm={(mode, start) => go({ mode, start })} onAdded={(repo) => setAdded((all) => [...all, repo])} onRemoved={(repo) => setAdded((all) => all.filter((r) => r.id !== repo.id))} />}
      </div>
    </Panel>
  );
}
const CloseAdd = ({ done }: { done: boolean }) => {
  const { t } = useTranslation("common");
  return <Button look={done ? "primary" : "normal"} onClick={useClosePanel()}>{t(done ? "done" : "close")}</Button>;
};


/** Its names, and what is seldom needed about its connection. */
export function EditRepository({ repo, onClose }: { repo: Repo; onClose: () => void }) {
  const { t } = useTranslation(["repos", "common"]);
  const [name, setName] = useState(repo.name);
  const [short, setShort] = useState(repo.short_name ?? "");
  const save = useMutation({
    mutationFn: async () => {
      if (!name.trim()) throw new Error(t("repos:edit.needsName"));
      await saveRepo(repo.id, { name: name.trim(), short_name: short.trim() });
    },
    onSuccess: () => { notify(t("repos:edit.saved")); onClose(); },
  });
  const isBackblaze = repo.kind === "backblaze";
  return (
    <Panel id="edit-repository" size="small" title={t("repos:edit.title")} onClose={onClose}
      footer={{ end: <><Cancel /><Button look="primary" disabled={save.isPending} onClick={() => save.mutate()}>{t(save.isPending ? "repos:edit.saving" : "repos:edit.save")}</Button></> }}>
      <form className="space-y-4 p-4" onSubmit={(e) => { e.preventDefault(); save.mutate(); }}>
        <div className="grid grid-cols-[1fr_9rem] gap-2">
          <Field label={t("repos:edit.name")}><Input value={name} onChange={(e) => setName(e.target.value)} /></Field>
          <Field label={t("repos:edit.short")}><Input value={short} maxLength={12} onChange={(e) => setShort(e.target.value)} /></Field>
        </div>
        {!repo.demo && !repo.own_connection && (
          <div className="flex items-center gap-3 border-t border-bd-soft pt-3">
            <Note className="flex-1">{t(isBackblaze ? "repos:edit.backblaze" : "repos:edit.connection")}</Note>
            <Button onClick={() => { onClose(); if (isBackblaze) openSettings("backblaze"); else showMoveConnection(repo); }}>{t(isBackblaze ? "repos:edit.toBackblaze" : "repos:move.button")}</Button>
          </div>
        )}
        {save.error && <p role="alert" className="text-xs text-danger">{save.error.message}</p>}
        <button type="submit" hidden>{t("repos:edit.save")}</button>
      </form>
    </Panel>
  );
}


/** Moves or copies the file kopia keeps the connection in to KopiaLens's own folder. */
export function MoveConnection({ repo, onClose }: { repo: Repo; onClose: () => void }) {
  const { t } = useTranslation(["repos", "connect"]);
  const at = { path: { repo: repo.id } };
  const { data, error } = useQuery({ queryKey: appKey("take-connection", repo.id), queryFn: ({ signal }) => api.get("/api/setup/repos/{repo}/take-connection", { ...at, signal }), staleTime: 0, retry: false });
  const [password, setPassword] = useState("");
  const go = useMutation({
    mutationFn: (mode: "move" | "copy") => api.post("/api/setup/repos/{repo}/take-connection", { mode, password }, at),
    onSuccess: (_, mode) => { void reloadRepos(); notify(t(mode === "move" ? "repos:move.moved" : "repos:move.copied")); onClose(); },
  });
  const warnings = data && !data.ours ? [
    ...(data.used_by.length ? [t("repos:move.usedBy", { apps: data.used_by.join(t("repos:and")) })] : []), ...(data.default ? [t("repos:move.default")] : []),
  ] : [];
  const offered = data && !data.ours;
  const failed = go.error?.message ?? error?.message;
  return (
    <Panel id="move-connection" size="question" title={t("repos:move.title")} onClose={onClose} footer={{
      end: <><Cancel />{offered && (
        <><Button disabled={!password || go.isPending} onClick={() => go.mutate("copy")}>{t(go.isPending && go.variables === "copy" ? "repos:move.copying" : "repos:move.copy")}</Button>
          <Button look="primary" disabled={!password || go.isPending} onClick={() => go.mutate("move")}>{t(go.isPending && go.variables === "move" ? "repos:move.moving" : "repos:move.go")}</Button></>
      )}</>,
    }}>
      <form className="space-y-3 p-4" onSubmit={(e) => { e.preventDefault(); if (password) go.mutate("move"); }}>
        {data && <Facts rows={[[t("repos:repository"), repo.name], [t("repos:move.from"), <span key="from" className="break-all">{data.from}</span>], ...(data.ours ? [] : [[t("repos:move.to"), <span key="to" className="break-all">{data.to}</span>] as const])]} />}
        {data?.ours && <Note>{t("repos:move.ours")}</Note>}
        {warnings.map((w) => <Callout key={w}>{w}</Callout>)}
        {offered && <><Field label={t("connect:password")}><Input type="password" value={password} onChange={(e) => setPassword(e.target.value)} /></Field><UseKeyLink repo={repo.id} name={repo.name} onFound={setPassword} /><Note>{t("repos:move.note")}</Note></>}
        {failed && <p role="alert" className="text-xs break-words text-danger">{failed}</p>}
      </form>
    </Panel>
  );
}


/** Takes a repository out of KopiaLens. The backups in it stay. */
export function RemoveRepository({ repo, onClose }: { repo: Repo; onClose: () => void }) {
  const { t } = useTranslation("repos");
  const { repo: open } = useOpenPlace();
  const [withFile, setWithFile] = useState(false);
  const { data, error } = useQuery({ queryKey: appKey("remove-preview", repo.id), queryFn: ({ signal }) => api.get("/api/setup/repos/{repo}/remove-preview", { path: { repo: repo.id }, signal }), staleTime: 0, retry: false });
  const go = useMutation({
    mutationFn: () => forgetRepo(repo.id, withFile),
    onSuccess: ({ failed }) => {
      const left = queryClient.getQueryData(appQuery.queryKey)?.repos.filter((r) => r.id !== repo.id) ?? [];
      dropRepository(repo.id);
      if (!left.length) return location.reload();
      if (failed.length) notifyWarning(t("remove.someLeft", { name: repo.name, count: failed.length })); else notify(t("remove.done", { name: repo.name }));
      if (open === repo.id) openRepo((left.find((r) => r.kind !== "backblaze") ?? left[0])?.id ?? "");
      void reloadRepos();
      onClose();
    },
  });
  const isBackblaze = repo.kind === "backblaze";
  const facts = data && (isBackblaze ? [["Backblaze", t("remove.untouched")], [t("remove.read"), t("remove.kept")]] as const : [
    [t("remove.data"), data.files.length ? t("remove.dataSize", { size: format.size(data.bytes), count: data.files.length }) : t("remove.noData")],
    [t("remove.repository"), t("remove.untouched")],
    [t("remove.file"), <span key="file" className="break-all">{data.managed_config ? data.config_file : t(data.config_file ? "remove.fileKept" : "remove.fileDefault")}</span>],
  ] as const);
  const failed = go.error?.message ?? error?.message;
  return (
    <Panel id="remove-repository" size="question" title={t("remove.title", { name: repo.name })} onClose={onClose}
      footer={{ end: <><Cancel /><Button look="danger" data-testid="remove-go" disabled={!data || go.isPending} onClick={() => go.mutate()}>{t(go.isPending ? "remove.busy" : "remove.confirm")}</Button></> }}>
      <div className="space-y-3 p-4">
        {facts && <Facts rows={facts} />}
        {!isBackblaze && <Note>{t("remove.note")}</Note>}
        {data?.managed_config && <Check checked={withFile} onChange={(e) => setWithFile(e.target.checked)} className="items-start [&>input]:mt-0.5"><span>{t("remove.withFile")}<span className="block text-muted">{t("remove.withFileNote")}</span></span></Check>}
        {failed && <p role="alert" className="text-xs break-words text-danger">{failed}</p>}
      </div>
    </Panel>
  );
}

