import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { type SpeedLimits as Limits, statsQuery } from "@/data/stats";
import { Button } from "@/ui/Button";
import { notify } from "@/ui/notice";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Callout, Field, Input, Note } from "@/ui/parts";

const MB = 1e6;
const shown = (bytes: number | null) => (bytes ? String(bytes / MB) : "");
/** Bytes a second, 0 for an empty field, or null when it isn't a number. */
function typed(text: string): number | null {
  const amount = Number(text.trim().replace(",", "."));
  return Number.isFinite(amount) && amount >= 0 ? Math.round(amount * MB) : null;
}

const Cancel = () => {
  const { t } = useTranslation("common");
  return <Button onClick={useClosePanel()}>{t("cancel")}</Button>;
};

function SpeedLimits({ repo, now, sharedWith, onClose }: { repo: string; now: Limits; sharedWith: string | null; onClose: () => void }) {
  const { t } = useTranslation("repository");
  const client = useQueryClient();
  const [upload, setUpload] = useState(shown(now.upload));
  const [download, setDownload] = useState(shown(now.download));
  const save = useMutation({
    mutationFn: () => {
      const [up, down] = [typed(upload), typed(download)];
      if (up === null || down === null) throw new Error(t("limits.notNumber"));
      return api.post("/api/repository/limits", { repo, upload: up, download: down });
    },
    onSuccess: ({ limits, restart_apps: apps }) => {
      client.setQueryData(statsQuery(repo).queryKey, (s) => s && s.parsed.details && { ...s, parsed: { ...s.parsed, details: { ...s.parsed.details, limits } } });
      notify(apps.length ? t("limits.savedRestart", { apps: apps.join(", ") }) : t("limits.saved"));
      onClose();
    },
  });
  const field = (id: "upload" | "download", value: string, set: (text: string) => void) => (
    <Field label={t(`limits.${id}`)}><Input inputMode="decimal" value={value} placeholder={t("limits.none")} data-testid={`limit-${id}`} onChange={(e) => set(e.target.value)} /></Field>
  );
  return (
    <Panel id="speed-limits" size="question" title={t("limits.title")} onClose={onClose}
      footer={{ end: <><Cancel /><Button look="primary" type="submit" form="speed-limits" data-testid="limits-save" disabled={save.isPending}>{t(save.isPending ? "limits.saving" : "limits.save")}</Button></> }}>
      <form id="speed-limits" className="space-y-3 p-4" onSubmit={(e) => { e.preventDefault(); save.mutate(); }}>
        <div className="grid gap-2 sm:grid-cols-2">{field("upload", upload, setUpload)}{field("download", download, setDownload)}</div>
        <Note>{t("limits.note")}</Note>
        {sharedWith && <Callout>{t("limits.shared", { app: sharedWith })}</Callout>}
        {save.error && <p role="alert" className="text-xs break-words text-danger">{save.error.message}</p>}
      </form>
    </Panel>
  );
}

/** How fast kopia may upload to and download from a repository. */
export const showSpeedLimits = (repo: string, now: Limits, sharedWith: string | null): void => showPanel((close) => <SpeedLimits repo={repo} now={now} sharedWith={sharedWith} onClose={close} />);
