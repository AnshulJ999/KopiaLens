import { useMutation } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { confirmKey, type NewKey as Made, skipKey } from "@/data/recovery";
import { Button } from "@/ui/Button";
import { ask } from "@/ui/confirm/confirm";
import { notify, notifyFailure } from "@/ui/notice";
import { Option } from "@/ui/Option";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Note } from "@/ui/parts";
import { KeyFields, KeyShown, NO_PROOF, useKeyForm } from "./KeyForm";
import { showRenew } from "./Renew";

interface Props {
  /** The one repository the key is for. */
  only?: string;
  /** Nobody asked for it, so it can be put off for good. */
  offered?: boolean;
  /** One that was made already, by somebody who had typed the password just before. */
  made?: Made;
  hasKey?: boolean;
}

function Buttons({ offered, onSkip, busy, go, off }: { offered: boolean; onSkip: () => void; busy: boolean; go: string; off: boolean }) {
  const { t } = useTranslation(["recovery", "common"]);
  const close = useClosePanel();
  return (
    <>
      {offered ? <Button data-testid="recovery-skip" onClick={onSkip}>{t("recovery:save.skip")}</Button> : <Button onClick={close}>{t("common:cancel")}</Button>}
      <Button look="primary" type="submit" form="recovery-new" data-testid="recovery-go" disabled={busy || off}>{go}</Button>
    </>
  );
}

/** Makes a recovery key: asks who wants it, shows it once, and lets it count when its last characters are typed. */
function NewKey({ only, offered = false, made: before, hasKey: startsWithKey = false, onClose }: Props & { onClose: () => void }) {
  const { t } = useTranslation("recovery");
  const form = useKeyForm(only);
  const [made, setMade] = useState<Made | null>(before ?? null);
  const [hasKey, setHasKey] = useState(startsWithKey);
  const [leaked, setLeaked] = useState(false);
  const [proof, setProof] = useState(NO_PROOF);
  const old = only ? form.recovery?.repos.find((r) => r.repo === only)?.own_key : form.recovery?.key;
  const name = only ? form.nameOf(only) : "";
  const confirm = useMutation({
    mutationFn: (sent: { id: string; ending: string; hasFile: boolean }) => confirmKey({ id: sent.id, ending: sent.ending, has_file: sent.hasFile, leaked }),
    onSuccess: ({ ticket }) => {
      onClose();
      if (leaked) showRenew(ticket);
      else notify(t(only ? "save.ownDone" : hasKey ? "save.haveDone" : "save.done", { name }));
    },
  });
  const send = () => {
    if (made) return confirm.mutate({ id: made.id, ending: proof.ending, hasFile: proof.hasFile });
    form.make.mutate(hasKey, {
      // Whoever typed a key has it
      onSuccess: (next) => { if (hasKey) confirm.mutate({ id: next.id, ending: next.key.slice(-4), hasFile: false }); else setMade(next); },
    });
  };
  const skip = () => void skipKey().then(onClose, notifyFailure);
  const mayClose = async (aside: boolean) => {
    if (!made || confirm.isSuccess) return true;
    if (aside) return false;
    return !!await ask({ title: t("save.leave.title"), body: t("save.leave.body"), ...(old && { note: t("save.leave.old") }), confirm: t("save.leave.go") });
  };
  const busy = form.make.isPending || confirm.isPending;
  const title = made ? t("save.title") : hasKey ? t("form.titleHave") : only ? t("form.titleOwn", { name }) : t(old ? "form.titleNew" : "form.title");
  const go = busy ? t(made ? "save.busy" : "form.busy") : t(made ? "save.continue" : hasKey ? "form.goHave" : old ? "form.goNew" : "form.go");
  return (
    <Panel id="recovery-new" size="question" title={title} onClose={onClose} mayClose={mayClose}
      footer={{ end: <Buttons offered={offered} onSkip={skip} busy={busy} go={go} off={made ? proof.ending.trim().length < 4 : !form.recovery || (hasKey && !form.key.trim())} /> }}>
      <form id="recovery-new" className="space-y-3 p-4" onSubmit={(e) => { e.preventDefault(); if (!busy) send(); }}>
        {made ? <KeyShown made={made} own={!!only} nameOf={form.nameOf} detailOf={form.detailOf} proof={proof} onProof={setProof} /> : (
          <>
            {!old && !hasKey && !only && <p className="text-xs">{t("what")} {t("none.note")}</p>}
            {old && !hasKey && (
              <div role="radiogroup" aria-label={t("form.reason")} className="space-y-2">
                <Option name="reason" on={!leaked} title={t("form.lost")} note={t("form.lostNote")} onChoose={() => setLeaked(false)} />
                <Option name="reason" on={leaked} title={t("form.leaked")} note={t("form.leakedNote")} onChoose={() => setLeaked(true)} />
              </div>
            )}
            <KeyFields form={form} hasKey={hasKey} />
            {!only && !old && <Note><button type="button" className="tap text-link underline underline-offset-2" data-testid="recovery-switch" onClick={() => { setHasKey(!hasKey); form.make.reset(); }}>{t(hasKey ? "form.back" : "none.have")}</button></Note>}
          </>
        )}
        {confirm.error && <p role="alert" className="text-xs break-words text-danger">{confirm.error.message}</p>}
      </form>
    </Panel>
  );
}

/** `gone`: told when it is closed, whichever way. */
export const showNewKey = (props: Props = {}, gone?: () => void): void => showPanel((close) => <NewKey {...props} onClose={close} />, gone);
