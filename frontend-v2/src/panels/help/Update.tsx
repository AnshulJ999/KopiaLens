import { useMutation, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { queryClient } from "@/data/client";
import { helpQuery, versionName } from "@/data/help";
import { i18next } from "@/text/i18n";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { notify, notifyFailure, notifyWarning } from "@/ui/notice";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Bar, Callout, Facts, Note } from "@/ui/parts";

const RUNNING: ReadonlySet<string> = new Set(["checking", "waiting", "downloading", "installing"]);
const STATES = ["checking", "waiting", "downloading", "installing", "none", "failed"] as const;

function Buttons({ installs, running, url, onInstall }: { installs: boolean; running: boolean; url: string | null; onInstall: () => void }) {
  const { t } = useTranslation(["update", "common"]);
  const close = useClosePanel();
  const get = () => { if (url) window.open(url, "_blank", "noopener"); close(); };
  return (
    <>
      {installs && url && <Button look="quiet" onClick={get}>{t("update:download")}</Button>}
      <Button onClick={close}>{t(running ? "common:close" : "update:later")}</Button>
      {installs ? <Button look="primary" disabled={running} data-testid="install-update" onClick={onInstall}>{t("update:install")}</Button> : <Button look="primary" disabled={!url} onClick={get}>{t("update:get")}</Button>}
    </>
  );
}

/** What is out, whether the licence covers it, and getting it. */
function UpdateWindow({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation("update");
  const { data } = useQuery({ ...helpQuery, refetchInterval: ({ state: { data: now } }) => (RUNNING.has(now?.update.install?.state ?? "") ? 2000 : false) });
  const install = useMutation({
    // The desktop app installs it, after indexing and jobs have finished.
    mutationFn: () => api.post("/api/help/install-update"),
    onSuccess: () => queryClient.setQueryData(helpQuery.queryKey, (h) => h && { ...h, update: { ...h.update, install: { state: "checking", pct: null, error: null, at: 0 } } }),
    onError: notifyFailure,
  });
  if (!data) return null;
  const { update } = data;
  const now = STATES.find((s) => s === update.install?.state);
  const running = RUNNING.has(now ?? "");
  const percent = update.install?.pct ?? null;
  return (
    <Panel id="update" size="small" title={update.latest ? t("title", { version: versionName({ version: update.latest, beta: update.latest_beta }) }) : t("none")} onClose={onClose}
      footer={{ end: <Buttons installs={update.can_install} running={running} url={update.url} onInstall={() => install.mutate()} /> }}>
      <div className="space-y-3 p-4">
        <Facts rows={[[t("have"), versionName(update)]]} />
        {update.licence && <Callout>{t("licence", { covers: update.licence.covers_through, latest: update.latest ?? "" })}{update.licence.latest_covered && ` ${t("covered", { covers: update.licence.covers_through, version: update.licence.latest_covered })}`}</Callout>}
        {update.notice && <Note>{update.notice}</Note>}
        {now && (
          <div className={cn("space-y-1.5", now === "failed" && "text-warn")}>
            <p aria-live="polite">{t(now === "downloading" && percent !== null ? "states.downloadingPercent" : `states.${now}`, { percent: percent ?? 0 })}</p>
            {running && <Bar value={now === "downloading" ? percent : null} label={t("none")} />}
            {update.install?.error && <Note>{update.install.error}</Note>}
          </div>
        )}
      </div>
    </Panel>
  );
}
export const showUpdate = (): void => showPanel((close) => <UpdateWindow onClose={close} />);

/** Asks now whether a newer version is out, and says what came of it. */
export function useUpdateCheck(): { check: () => void; isChecking: boolean } {
  const ask = useMutation({
    mutationFn: () => api.post("/api/help/check-updates"),
    onSuccess: async ({ ok, update }) => {
      queryClient.setQueryData(helpQuery.queryKey, (h) => h && { ...h, update });
      if (!ok) notifyWarning(i18next.t("update:cantCheck"));
      else if (update.available) showUpdate();
      else notify(i18next.t("update:latest", { version: versionName(update) }));
    },
    onError: () => notifyWarning(i18next.t("update:cantCheck")),
  });
  return { check: () => ask.mutate(), isChecking: ask.isPending };
}
