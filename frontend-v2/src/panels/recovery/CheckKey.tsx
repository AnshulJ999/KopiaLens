import { useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { appQuery } from "@/data/app";
import { checkKey, type Covered, fileOf, recoveryQuery } from "@/data/recovery";
import { Button } from "@/ui/Button";
import { download } from "@/ui/download";
import { notifyFailure } from "@/ui/notice";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Field, Input, Note } from "@/ui/parts";

const Close = () => {
  const { t } = useTranslation("common");
  return <Button onClick={useClosePanel()}>{t("close")}</Button>;
};

/** Why a key doesn't open a repository, in a few words. */
export function useWhyNot(): (r: Covered) => string {
  const { t } = useTranslation("recovery");
  return (r) => {
    if (r.own_key) return t("why.ownKey");
    if (r.state === "impossible") return t(r.why === "backblaze" ? "why.backblaze" : "why.server");
    if (r.state === "covered" || r.state === "only_here") return "";
    return r.older_key ? t("why.olderKey") : t(`why.${r.state}`);
  };
}

/** Whether a key was written down correctly, tried on everything it is to open. */
function CheckKey({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation("recovery");
  const { data: recovery } = useQuery(recoveryQuery);
  const { data: repos = [] } = useQuery({ ...appQuery, select: (s) => s.repos });
  const [key, setKey] = useState("");
  const check = useMutation({ mutationFn: () => checkKey(key.trim()) });
  const save = useMutation({ mutationFn: () => fileOf(key.trim()), onSuccess: (file) => download("kopialens-recovery-key.txt", file), onError: notifyFailure });
  const whyNot = useWhyNot();
  const all = (recovery?.repos ?? []).filter((r) => r.state !== "impossible");
  const said = check.data;
  const not = said && !said.only ? all.filter((r) => !said.repos.includes(r.repo)) : [];
  const count = said?.repos.length ?? 0;
  const some = count > 0 && t("check.repos", { count, all: all.length });
  const app = said?.kopialens && recovery?.asks_for !== "repositories" && t("check.app");
  const what = app && some ? t("check.both", { app, repos: some }) : app || some;
  return (
    <Panel id="recovery-check" size="question" title={t("check.title")} onClose={onClose}
      footer={{ start: said && <Button disabled={save.isPending} title={t("check.fileNote")} data-testid="recovery-file-again" onClick={() => save.mutate()}>{t("check.file")}</Button>,
        end: <><Close />{!said && <Button look="primary" type="submit" form="recovery-check" data-testid="recovery-check-go" disabled={check.isPending || !key.trim()}>{t(check.isPending ? "check.busy" : "check.go")}</Button>}</> }}>
      <form id="recovery-check" className="space-y-3 p-4" onSubmit={(e) => { e.preventDefault(); if (key.trim() && !check.isPending) check.mutate(); }}>
        <Field label={t("form.key")}><Input value={key} spellCheck={false} data-testid="recovery-typed" onChange={(e) => { setKey(e.target.value); check.reset(); }} className="font-mono" /></Field>
        {said && <output data-testid="recovery-opens" className="block rounded-md border border-ok-bd bg-ok-bg px-2.5 py-1.5 text-xs text-ok">{what ? t("check.opens", { what }) : t("check.nothing")}</output>}
        {not.map((r) => <Note key={r.repo}>{t("check.not", { name: repos.find((x) => x.id === r.repo)?.name ?? r.repo, why: whyNot(r) || t("why.none") })}</Note>)}
        {check.error && <p role="alert" className="text-xs break-words text-danger">{check.error.message}</p>}
      </form>
    </Panel>
  );
}

export const showCheckKey = (): void => showPanel((close) => <CheckKey onClose={close} />);
