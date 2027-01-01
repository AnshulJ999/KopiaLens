import { useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { helpersQuery, joinOther, leaveOther } from "@/data/drives";
import * as format from "@/format/format";
import { SetButton } from "@/panels/settings/controls";
import { Row } from "@/panels/settings/Row";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { notify, notifyFailure } from "@/ui/notice";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Callout, Field, Input, Note } from "@/ui/parts";

function Cancel() {
  const { t } = useTranslation("common");
  return <Button onClick={useClosePanel()}>{t("cancel")}</Button>;
}

/** The address and the code that the other KopiaLens shows under "Add a computer". */
function Join({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation("drives");
  const [address, setAddress] = useState("");
  const [code, setCode] = useState("");
  const isReady = !!address.trim() && !!code.trim();
  const join = useMutation({ mutationFn: () => joinOther(address.trim(), code.trim()), onSuccess: () => { notify(t("join.done")); onClose(); } });
  return (
    <Panel id="join-other" size="question" title={t("join.title")} onClose={onClose}
      footer={{ end: <><Cancel /><Button look="primary" type="submit" form="join-other" data-testid="join-go" disabled={!isReady || join.isPending}>{t(join.isPending ? "join.busy" : "join.go")}</Button></> }}>
      <form id="join-other" className="space-y-3 p-4" onSubmit={(e) => { e.preventDefault(); if (isReady) join.mutate(); }}>
        <Note>{t("join.lead")}</Note>
        <Field label={t("join.address")}><Input value={address} spellCheck={false} placeholder="http://nas:7123" ref={(box) => { if (box && !address) box.focus(); }} onChange={(e) => setAddress(e.target.value)} className="font-mono" /></Field>
        <Field label={t("join.code")}><Input value={code} spellCheck={false} autoComplete="off" placeholder="XXXX-XXXX" onChange={(e) => setCode(e.target.value)} className="max-w-48 font-mono" /></Field>
        {join.error && <Callout danger role="alert">{join.error.message}</Callout>}
      </form>
    </Panel>
  );
}

/** In Settings: whether this computer sends the lists of its drives to another KopiaLens. */
export function JoinRow() {
  const { t } = useTranslation("drives");
  const { data } = useQuery(helpersQuery);
  const here = data?.this;
  const leave = async () => {
    if (await ask({ title: t("join.leaveTitle"), body: t("join.leaveBody"), confirm: t("join.leave") })) await leaveOther().catch(notifyFailure);
  };
  const isWaiting = !!here?.error || !!here?.locked;
  const state = !here?.joined ? "" : here.error ? t("join.failed", { address: here.address ?? "", reason: here.error }) : here.locked ? t("join.locked", { address: here.address ?? "" }) : here.at ? t("join.sends", { address: here.address ?? "", when: format.ago(here.at) }) : t("join.joined", { address: here.address ?? "" });
  return (
    <Row name="helper" below={state && <Note className={cn("mt-1 break-words", isWaiting ? "text-warn" : "text-ok")}>{state}</Note>}>
      <SetButton data-testid="join-other" disabled={!data} onClick={() => (here?.joined ? void leave() : showPanel((close) => <Join onClose={close} />))}>{t(here?.joined ? "join.leave" : "join.open")}</SetButton>
    </Row>
  );
}
