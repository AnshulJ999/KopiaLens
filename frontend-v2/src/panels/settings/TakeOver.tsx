import { useMutation } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import * as format from "@/format/format";
import { Button } from "@/ui/Button";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { FactList } from "@/ui/panel/parts";
import { Callout, Field, Input, Note } from "@/ui/parts";
import { pickFolder } from "@/ui/pickFolder";
import { HIGH } from "./controls";
import { restartNow } from "./restart";

function Leave({ name }: { name: string }) {
  return <Button onClick={useClosePanel()}>{name}</Button>;
}

/** Lets a new install go on from the copy another one made of its data. Shows what is in it first. */
function TakeOver({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation(["config", "common"]);
  const [dir, setDir] = useState("");
  const [secret, setSecret] = useState("");
  const [restartError, setRestartError] = useState("");
  const look = useMutation({ mutationFn: (folder: string) => api.get("/api/index/backups/look", { query: { dir: folder } }) });
  const go = useMutation({ mutationFn: () => api.post("/api/index/backups/take-over", { dir: dir.trim(), ...(secret.trim() && { secret: secret.trim() }) }) });
  const choose = (folder: string) => { setDir(folder); look.reset(); go.reset(); };
  const browse = async () => {
    const folder = await pickFolder(dir);
    if (folder) { choose(folder); look.mutate(folder); }
  };
  const found = look.data;
  const restart = () => void restartNow().then((ok) => { if (ok) onClose(); else setRestartError(t("config:done.byService")); }, (e: Error) => setRestartError(e.message));

  if (go.data) {
    return (
      <Panel id="take-over" size="question" title={t("config:takeOver.done")} onClose={onClose} footer={{ end: <><Leave name={t("config:done.later")} /><Button look="primary" data-testid="take-over-restart" onClick={restart}>{t("config:done.restart")}</Button></> }}>
        <div className="space-y-2 p-4 text-xs">
          <p>{t(found?.has_keys ? "config:takeOver.nextKey" : "config:takeOver.next")}</p>
          <p>{t(go.data.connected.length ? "config:takeOver.connected" : go.data.has_connections ? "config:takeOver.connects" : "config:takeOver.connectYourself", { count: go.data.connected.length })}</p>
          {go.data.not_connected.map(({ repo, error }) => <p key={repo} className="break-words text-warn">{t("config:takeOver.notConnected", { name: found?.repos.find((r) => r.id === repo)?.name ?? repo, reason: error })}</p>)}
          {restartError && <p role="alert" className="text-danger">{restartError}</p>}
        </div>
      </Panel>
    );
  }
  return (
    <Panel id="take-over" size="medium" title={t("config:takeOver.title")} onClose={onClose}
      footer={{ end: <><Leave name={t("common:cancel")} />{found
        ? <Button look="primary" data-testid="take-over-go" disabled={!found.may_take_over || go.isPending} onClick={() => go.mutate()}>{t(go.isPending ? "config:takeOver.busy" : "config:takeOver.go")}</Button>
        : <Button look="primary" type="submit" form="take-over" data-testid="take-over-look" disabled={!dir.trim() || look.isPending}>{t("config:takeOver.look")}</Button>}</> }}>
      <div className="space-y-3 p-4">
        <Note>{t("config:takeOver.lead")}</Note>
        <form id="take-over" onSubmit={(e) => { e.preventDefault(); if (dir.trim()) look.mutate(dir.trim()); }}>
          <Field label={t("config:takeOver.folder")}>
            <span className="flex gap-2"><Input value={dir} data-testid="take-over-dir" spellCheck={false} onChange={(e) => choose(e.target.value)} className={`${HIGH} flex-1 font-mono text-xs font-normal`} /><Button className={HIGH} onClick={() => void browse()}>{t("config:takeOver.browse")}</Button></span>
          </Field>
        </form>
        {found && (
          <div data-testid="take-over-found" className="space-y-3">
            <FactList rows={[
              [t("config:takeOver.from"), [found.computer ?? "—", ...(found.app_version ? [`KopiaLens ${found.app_version}`] : [])].join(" · ")],
              [t("config:takeOver.made"), found.at ? format.moment(found.at) : "—"],
              [t("config:takeOver.repos"), found.repos.map((r) => r.name ?? r.id).join(", ") || t("config:none")],
              [t("config:takeOver.drives"), format.count(found.drives)],
            ]} />
            {!found.may_take_over ? <Callout>{t("config:takeOver.notNew")}</Callout> : (
              <>
                {(found.has_keys || found.by_key > 0) && (
                  <form className="space-y-1" onSubmit={(e) => { e.preventDefault(); if (!go.isPending) go.mutate(); }}>
                    <Field label={t(found.has_keys ? "config:takeOver.secret" : "config:takeOver.key")}><Input type="password" value={secret} data-testid="take-over-secret" autoComplete="off" onChange={(e) => { setSecret(e.target.value); go.reset(); }} /></Field>
                    <Note>{t(found.has_keys ? "config:takeOver.secretNote" : "config:takeOver.keyNote")}</Note>
                  </form>
                )}
                <Note>{t("config:takeOver.replaces")}</Note>
              </>
            )}
          </div>
        )}
        {(look.error ?? go.error) && <Callout danger role="alert">{(look.error ?? go.error)?.message}</Callout>}
      </div>
    </Panel>
  );
}

export const showTakeOver = (): void => showPanel((close) => <TakeOver onClose={close} />);
