import { useQuery } from "@tanstack/react-query";
import { useParams, useRouteContext } from "@tanstack/react-router";
import { lazy, Suspense, useEffect } from "react";
import { tabsOf } from "@/address/places";
import { appQuery, repoKind, setupQuery } from "@/data/app";

import { useStyles } from "@/format/styles";
import { useAppearance } from "@/look/appearance";
import { useDesign } from "@/look/design";
import { useIsPhone } from "@/look/layout";
import { useSettled } from "@/look/settled";
import { JobPanelHost } from "@/panels/job/JobPanel";
import { openSettings } from "@/panels/settings/openSettings";
import { ThingHost } from "@/panels/thing/ThingPanel";
import { takeNote } from "@/state/browser";
import { usePref } from "@/state/prefs";
import { ConfirmHost } from "@/ui/confirm/ConfirmHost";
import { notify } from "@/ui/notice";
import { PanelHost } from "@/ui/panel/open";
import { ProNotice } from "@/ui/pro";
import { Banners } from "./Banners";
import { Unlock } from "./Unlock";
import { Header } from "./Header";
import { NoRepository } from "./NoRepository";
import { BottomBar } from "./PhoneNav";
import { Starting } from "./Starting";
import { TabStrip } from "./strip/TabStrip";
import { TabHost } from "./TabHost";

// Seen once, so it is loaded when it is needed.
const Setup = lazy(() => import("@/setup/Setup"));
const enterLicence = () => openSettings("licence");

export function App() {
  const { app } = useRouteContext({ from: "__root__" });
  const { data } = useQuery({ ...appQuery, enabled: app !== null });
  const { data: setup } = useQuery(setupQuery);
  const { repo: open, tab } = useParams({ strict: false });
  const styles = useStyles();
  const phone = useIsPhone();
  // Tables measure their text and rows once, so what changes those builds them again.
  const look = useSettled(useAppearance(({ density, densityPct, densitySpace, font }) => `${density} ${densityPct} ${densitySpace} ${font}`));
  const rowHeight = useDesign("rowheight", "30");
  const icons = `${useDesign("fileicons", "setting")} ${String(usePref("file_icons"))}`;
  useEffect(() => { const left = takeNote(); if (left) notify(left); }, []);
  if (setup?.needed) return <Suspense fallback={<Starting />}><Setup /></Suspense>;
  if (!data) return <Starting />;
  const repo = data.repos.find((r) => r.id === open);
  if (!repo) return <div className="flex h-full flex-col"><NoRepository /><PanelHost /><JobPanelHost /><ConfirmHost /><ProNotice onEnter={enterLicence} /></div>;
  const saved = data.settings.kopialens?.tab_order;
  const tabs = tabsOf(repoKind(repo), Array.isArray(saved) ? saved.map(String) : []);
  return (
    <div className="flex h-full flex-col">
      <Header repos={data.repos} open={repo} tabs={tabs} />
      {tab && !phone && (
        <div className="shrink-0 border-b border-bd-soft bg-chrome px-3">
          <TabStrip open={{ repo: repo.id, tab }} tabs={tabs} repos={data.repos} />
        </div>
      )}
      <main className="flex min-h-0 flex-1 flex-col px-4 pt-2 pb-4 phone:px-3">
        <Banners open={repo} />
        <div className="min-h-0 flex-1">{tab && <TabHost key={JSON.stringify([styles, look, rowHeight, icons])} open={{ repo: repo.id, tab }} tabs={tabs} />}</div>
      </main>
      {phone && <BottomBar tabs={tabs} open={repo} />}
      <ThingHost />
      <PanelHost />
      <JobPanelHost />
      <Unlock />
      <ConfirmHost />
      <ProNotice onEnter={enterLicence} />
    </div>
  );
}
