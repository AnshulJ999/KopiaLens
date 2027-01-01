import { useState } from "react";
import { useTranslation } from "react-i18next";
import { closeThing } from "@/address/panel";
import { useWhyOff } from "@/data/permissions";
import { startJob } from "@/panels/job/job";
import { Button } from "@/ui/Button";
import { ask } from "@/ui/confirm/confirm";
import { useClosePanel } from "@/ui/panel/Panel";
import { Note } from "@/ui/parts";
import { proAllows, ProMark } from "@/ui/pro";
import type { Deletion } from "./deletion";

interface Props {
  repo: string;
  d: Deletion;
  /** What the question before it says. */
  title: string;
  /** What the button does, with its count. */
  action: string;
}

/** The one red button of a delete: asks with the facts, starts the job, and closes what was about the deleted thing. */
export function Go({ repo, d, title, action }: Props) {
  const { t } = useTranslation(["remove", "common"]);
  const close = useClosePanel();
  const off = useWhyOff(repo, "full");
  const [busy, setBusy] = useState(false);
  const run = async () => {
    if (!d.job || (d.feature && !proAllows(d.feature, repo))) return;
    const yes = await ask({
      title, facts: [d.what, ...d.facts], ...(d.callout && { callout: d.callout }), note: `${d.dry.checked ? "" : `${t("noDryRun")} `}${d.note ?? t("spaceLater")}`,
      ...(d.command && { command: d.command }), confirm: action, danger: true,
    });
    if (!yes) return;
    setBusy(true);
    const id = await startJob(d.job.kind, repo, d.job.params, d.label);
    setBusy(false);
    if (!id) return d.again();
    d.started?.();
    close();
    closeThing();
  };
  return (
    <>
      {off && <Note className="text-warn">{off}</Note>}
      <Button onClick={close}>{t("common:cancel")}</Button>
      <Button look="danger" data-testid="delete-go" disabled={!d.job || d.dry.running || busy || off !== null} onClick={() => void run()}>{action}… <ProMark feature={d.feature} repo={repo} /></Button>
    </>
  );
}
