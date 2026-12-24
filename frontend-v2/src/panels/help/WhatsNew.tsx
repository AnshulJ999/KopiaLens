import { useQuery } from "@tanstack/react-query";
import { Suspense, useEffect } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { queryClient } from "@/data/client";
import { changesQuery, helpQuery, versionName } from "@/data/help";
import * as format from "@/format/format";
import { useDesign } from "@/look/design";
import { recall, remember } from "@/state/browser";
import { Button } from "@/ui/Button";
import { later } from "@/ui/later";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { showPanel } from "@/ui/panel/open";
import { Note } from "@/ui/parts";
import { showUpdate } from "./Update";

const Changes = later(() => import("./Changes").then((m) => ({ default: m.Changes })));

/** The list of changes, fetched when it is first looked at. */
export const ChangeList = ({ of }: { of: "installed" | "update" }) => {
  const { t } = useTranslation("common");
  return <Suspense fallback={<Note>{t("loading")}</Note>}><Changes of={of} /></Suspense>;
};

function CloseButton() {
  const { t } = useTranslation("common");
  return <Button look="primary" onClick={useClosePanel()}>{t("close")}</Button>;
}

function WhatsNew({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation("update");
  const { data: help } = useQuery(helpQuery);
  const { data: changes, isSuccess } = useQuery(changesQuery("installed"));
  const date = changes?.versions.length === 1 ? changes.versions[0]?.date : null;
  // Shown once after an update: seen as soon as the list stands, in every browser.
  const isNews = !!help?.changes_unseen && isSuccess;
  useEffect(() => {
    if (!isNews) return;
    queryClient.setQueryData(helpQuery.queryKey, (h) => h && { ...h, changes_unseen: false });
    void api.post("/api/help/changes/seen").catch(() => { /* it is shown again next time */ });
  }, [isNews]);
  if (!help) return null;
  return (
    <Panel id="whats-new" size="medium" title={t("whatsNew", { version: versionName(help.update) })} subtitle={date && format.day(Date.parse(date) / 1000)} onClose={onClose}
      footer={{ start: <a href={`${help.links.repo}/releases`} target="_blank" rel="noopener noreferrer" className="text-xs text-muted underline underline-offset-2 hover:text-fg">{t("allReleases")}</a>, end: <CloseButton /> }}>
      <div className="p-4"><ChangeList of="installed" /></div>
    </Panel>
  );
}
export const showWhatsNew = (): void => showPanel((close) => <WhatsNew onClose={close} />);

/** What the app says by itself once it stands: what an update brought, and, where that is chosen, that another is out. */
export function useVersionNews(isShown: boolean): void {
  const { data } = useQuery(helpQuery);
  const opens = useDesign<"click" | "self">("updatewindow", "click") === "self";
  const isUnseen = isShown && !!data?.changes_unseen;
  useEffect(() => {
    if (!isUnseen) return;
    void queryClient.ensureQueryData(changesQuery("installed")).then(({ versions }) => { if (versions.length) showWhatsNew(); }).catch(() => { /* next time */ });
  }, [isUnseen]);
  const offer = isShown && opens && !isUnseen && data?.update.available && !data.update.skipped ? data.update.latest : null;
  useEffect(() => {
    if (!offer || recall("kl-update-offered", "") === offer) return;
    remember("kl-update-offered", offer);
    showUpdate();
  }, [offer]);
}
