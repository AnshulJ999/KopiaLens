import { useMutation } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { UseKeyLink } from "@/panels/recovery/UseKey";
import { Button } from "@/ui/Button";
import { notify, notifyWarning } from "@/ui/notice";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Callout, Field, Input, Note } from "@/ui/parts";

const Cancel = ({ off }: { off: boolean }) => {
  const { t } = useTranslation("common");
  return <Button disabled={off} onClick={useClosePanel()}>{t("cancel")}</Button>;
};

function ChangePassword({ repo, known, onClose }: { repo: string; known: string; onClose: () => void }) {
  const { t } = useTranslation("repository");
  const [current, setCurrent] = useState(known);
  const [next, setNext] = useState("");
  const [again, setAgain] = useState("");
  const change = useMutation({
    mutationFn: () => {
      if (!current || !next.trim()) throw new Error(t("password.missing"));
      if (next !== again) throw new Error(t("password.differ"));
      return api.post("/api/repository/password", { repo, current, new: next });
    },
    onSuccess: ({ ask_again: apps }) => {
      if (apps.length) notifyWarning(t("password.changedApps", { apps: apps.join(", ") }));
      else notify(t("password.changed"));
      onClose();
    },
  });
  const secret = (id: "current" | "next" | "again", value: string, set: (text: string) => void) => (
    <Field label={t(`password.${id}`)}><Input type="password" value={value} autoComplete={id === "current" ? "off" : "new-password"} data-testid={`password-${id}`} onChange={(e) => set(e.target.value)} /></Field>
  );
  return (
    <Panel id="change-password" size="question" title={t("password.title")} onClose={onClose} mayClose={() => !change.isPending}
      footer={{ end: <><Cancel off={change.isPending} /><Button look="primary" type="submit" form="change-password" data-testid="password-change" disabled={change.isPending}>{t(change.isPending ? "password.changing" : "password.change")}</Button></> }}>
      <form id="change-password" className="space-y-3 p-4" onSubmit={(e) => { e.preventDefault(); change.mutate(); }}>
        <div className="flex flex-col gap-1">{secret("current", current, setCurrent)}{!known && <UseKeyLink repo={repo} onFound={setCurrent} />}</div>
        <div className="grid gap-2 sm:grid-cols-2">{secret("next", next, setNext)}{secret("again", again, setAgain)}</div>
        <Callout>{t("password.keep")}</Callout>
        <Note>{t("password.others")}</Note>
        {change.error && <p role="alert" className="text-xs break-words text-danger">{change.error.message}</p>}
      </form>
    </Panel>
  );
}

/** Gives a repository a new password. `known`: the one it has, where somebody has just got it back. */
export const showChangePassword = (repo: string, known = ""): void => showPanel((close) => <ChangePassword repo={repo} known={known} onClose={close} />);
