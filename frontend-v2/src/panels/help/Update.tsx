import { useMutation, useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { queryClient } from "@/data/client";
import { changesQuery, helpQuery, versionName } from "@/data/help";
import { i18next } from "@/text/i18n";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { notify, notifyFailure, notifyWarning } from "@/ui/notice";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Bar, Callout, Facts, Note } from "@/ui/parts";
import { ChangeList } from "./WhatsNew";

const RUNNING: ReadonlySet<string> = new Set(["checking", "waiting", "downloading", "installing"]);
const STATES = ["checking", "waiting", "downloading", "installing", "none", "failed"] as const;

function Buttons({ installs, running, url, onInstall }: { installs: boolean; running: boolean; url: string | null; onInstall: () => void }) {
  const { t } = useTranslation(["update", "common"]);
  const close = useClosePanel();
  const get = () => { if (url) window.open(url, "_blank", "noopener"); close(); };
  return (
    <>
      {installs && url && <Button look="quiet" onClick={get} className="phone:hidden">{t("update:download")}</Button>}
      <Button onClick={close}>{t(running ? "common:close" : "update:later")}</Button>
      {installs ? <Button look="primary" disabled={running} data-testid="install-update" onClick={onInstall}>{t("update:install")}</Button> : <Button look="primary" disabled={!url} onClick={get}>{t("update:get")}</Button>}
    </>
  );
}

function Skip({ version, name }: { version: string; name: string }) {
  const { t } = useTranslation("update");
  const close = useClosePanel();
  const skip = useMutation({
    mutationFn: () => api.post("/api/help/skip-update", { version }),
    onSuccess: ({ update }) => {
      queryClient.setQueryData(helpQuery.queryKey, (h) => h && { ...h, update });
      notify(t("skipped", { version: name }));
      close();
    },
    onError: notifyFailure,
  });
  return <Button look="quiet" className="-ml-2.5" title={t("skipTip")} disabled={skip.isPending} data-testid="skip-update" onClick={() => skip.mutate()}>{t("skip")}</Button>;
}

/** What is out and what is new in it, whether the licence covers it, and getting it. */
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
  const name = update.latest ? versionName({ version: update.latest, beta: update.latest_beta }) : "";
  return (
    <Panel id="update" size="medium" title={name ? t("title", { version: name }) : t("none")} onClose={onClose}
      footer={{ start: update.latest && !update.skipped && !running && <Skip version={update.latest} name={name} />, end: <Buttons installs={update.can_install} running={running} url={update.url} onInstall={() => install.mutate()} /> }}>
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
        {update.latest && <section className="min-h-24 space-y-2 pt-1"><h2 className="font-semibold">{t("news")}</h2><ChangeList of="update" /></section>}
      </div>
    </Panel>
  );
}
export const showUpdate = (): void => {
  // Notes that couldn't be read last time are asked for again.
  if (!queryClient.getQueryData(changesQuery("update").queryKey)?.versions.length) queryClient.removeQueries({ queryKey: changesQuery("update").queryKey });
  showPanel((close) => <UpdateWindow onClose={close} />);
};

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
