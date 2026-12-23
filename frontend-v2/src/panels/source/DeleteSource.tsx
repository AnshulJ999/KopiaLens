import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { folderOf } from "@/data/owners";
import { sourceQuery } from "@/data/newSnapshot";
import { useWhyOff } from "@/data/permissions";
import * as format from "@/format/format";
import { startJob } from "@/panels/job/job";
import { Button } from "@/ui/Button";
import { ask } from "@/ui/confirm/confirm";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Check, Facts, Note } from "@/ui/parts";

interface Props {
  repo: string;
  source: string;
  /** What deleting it would give back, where that is known. */
  reclaimable?: number | null | undefined;
}

function Buttons({ repo, source, reclaimable, policyToo }: Props & { policyToo: boolean }) {
  const { t } = useTranslation(["sources", "common", "dashboard"]);
  const close = useClosePanel();
  const off = useWhyOff(repo, "full");
  const { data } = useQuery(sourceQuery(repo, source));
  const [busy, setBusy] = useState(false);
  const folder = folderOf(source);
  const count = data?.snapshots ?? 0;
  const params = { source, delete_policy: policyToo && !!data?.has_policy };
  const run = async () => {
    const yes = await ask({
      title: t("delete.ask", { folder }),
      facts: [
        [t("delete.source"), source], [t("delete.snapshots"), format.count(count)],
        ...(data?.pinned ? [[t("delete.pinned"), t("delete.pinnedToo", { count: data.pinned })] as const] : []),
        ...(reclaimable === null || reclaimable === undefined ? [] : [[t("dashboard:columns.reclaimable"), format.size(reclaimable)] as const]),
        [t("delete.policy"), t(!data?.has_policy ? "delete.policyNone" : policyToo ? "delete.policyDeleted" : "delete.policyKept")],
      ],
      callout: t("delete.forever"), calloutDanger: true, note: t("delete.later"), typed: t("delete.word"), confirm: t("delete.confirm", { count }), danger: true,
    });
    if (!yes) return;
    setBusy(true);
    const id = await startJob("source_delete", repo, params, folder);
    setBusy(false);
    if (id) close();
  };
  return (
    <>
      {off && <Note className="text-warn">{off}</Note>}
      <Button onClick={close}>{t("common:cancel")}</Button>
      <Button disabled={!data} onClick={() => void startJob("source_delete", repo, { ...params, dry: true }, folder)}>{t("delete.dryRun")}</Button>
      <Button look="danger" data-testid="delete-source" disabled={!data || busy || off !== null} onClick={() => void run()}>{t("delete.button", { count })}</Button>
    </>
  );
}

/** Deletes every snapshot of one folder. */
export function DeleteSource({ onClose, ...props }: Props & { onClose: () => void }) {
  const { t } = useTranslation("sources");
  const { repo, source } = props;
  const [policyToo, setPolicyToo] = useState(false);
  const { data, error } = useQuery(sourceQuery(repo, source));
  return (
    <Panel id="delete-source" size="question" title={<span className="truncate" translate="no">{t("delete.title", { folder: folderOf(source) })}</span>} help={t("delete.help")} docs="delete-snapshots#delete-a-source" onClose={onClose}
      footer={{ end: <Buttons {...props} policyToo={policyToo} /> }}>
      <div className="space-y-3 p-4">
        {error && <p role="alert" className="text-xs text-danger">{error.message}</p>}
        {!data && !error && <Note>{t("delete.reading")}</Note>}
        {data && (
          <>
            <Facts rows={[
              [t("delete.source"), <span key="source" translate="no" className="font-mono">{source}</span>],
              [t("delete.snapshots"), format.count(data.snapshots)],
              ...(data.pinned ? [[t("delete.pinned"), <span key="pinned" className="text-warn">{t("delete.pinnedToo", { count: data.pinned })}</span>] as const] : []),
            ]} />
            {data.has_policy && <Check checked={policyToo} onChange={(e) => setPolicyToo(e.target.checked)}>{t("delete.alsoPolicy")}</Check>}
          </>
        )}
      </div>
    </Panel>
  );
}
