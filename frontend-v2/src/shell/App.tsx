import { useQuery } from "@tanstack/react-query";
import { Navigate, useParams, useRouteContext } from "@tanstack/react-router";
import { lazy, Suspense, useEffect } from "react";
import { isPage, tabsOf } from "@/address/places";
import { openTab } from "@/address/view";
import { appQuery, repoKind, setupQuery } from "@/data/app";
import { useStyles } from "@/format/styles";
import { useAppearance } from "@/look/appearance";
import { useDesign } from "@/look/design";
import { useIsPhone } from "@/look/layout";
import { useSettled } from "@/look/settled";
import { DocsHost } from "@/panels/help/docs/DocsHost";
import { startTour } from "@/panels/help/startTour";
import { useVersionNews } from "@/panels/help/WhatsNew";
import { JobPanelHost } from "@/panels/job/JobPanel";
import { openSettings } from "@/panels/settings/openSettings";
import { useThemeDock } from "@/panels/theme/dock";
import { ThingHost } from "@/panels/thing/ThingPanel";
import { takeAfterSetup } from "@/setup/after";
import { usePref } from "@/state/prefs";
import { ConfirmHost } from "@/ui/confirm/ConfirmHost";
import { fetchParts, later } from "@/ui/later";
import { PanelHost } from "@/ui/panel/open";
import { ProNotice } from "@/ui/pro";
import { Banners } from "./Banners";
import { Unlock } from "./Unlock";
import { Header } from "./Header";
import { NoRepository } from "./NoRepository";
import { BottomBar } from "./PhoneNav";
import { Starting } from "./Starting";
import { useStartNotes } from "./startNotes";
import { TabStrip } from "./strip/TabStrip";
import { TabHost } from "./TabHost";

// Seen once, so it is loaded when it is needed.
const Setup = lazy(() => import("@/setup/Setup"));
const ThemeDock = later(() => import("@/panels/theme/ThemeDock").then((m) => ({ default: m.ThemeDock })));
const enterLicence = () => openSettings("licence");
/** The first page has to stand before the tour points at its parts. */
const TOUR_AFTER = 800;

export function App() {
  const { app } = useRouteContext({ from: "__root__" });
  const { data } = useQuery({ ...appQuery, enabled: app !== null });
  const { data: setup } = useQuery(setupQuery);
  const { repo: open, tab } = useParams({ strict: false });
  const styles = useStyles();
  const phone = useIsPhone();
  // Tables measure their text and rows once, so what changes those builds them again.
  const look = useSettled(useAppearance(({ density, densityPct, densitySpace, font, fontName }) => `${density} ${densityPct} ${densitySpace} ${font} ${fontName}`));
  const rowHeight = useDesign("rowheight", "30");
  const hasOverview = useDesign("newdash", "on") === "on";
  const icons = `${useDesign("fileicons", "setting")} ${String(usePref("file_icons"))}`;
  useStartNotes();
  const isTheming = useThemeDock((d) => d.isOpen);
  const isShown = !setup?.needed && !!data?.repos.some((r) => r.id === open);
  useEffect(() => {
    if (!isShown) return;
    const then = takeAfterSetup();
    if (then === "tour") setTimeout(startTour, TOUR_AFTER);
    if (then === "new-backup" && open) openTab(open, "new-backup");
    fetchParts();
  }, [isShown, open]);
  useVersionNews(isShown);
  if (setup?.needed) return <><Suspense fallback={<Starting />}><Setup /></Suspense><DocsHost /></>;
  if (!data) return <Starting />;
  const repo = data.repos.find((r) => r.id === open);
  const saved = data.settings.kopialens?.tab_order;
  const tabs = repo ? tabsOf(repoKind(repo), Array.isArray(saved) ? saved.map(String) : [], hasOverview) : [];
  const [first] = tabs;
  if (repo && first && tab && !tabs.some((x) => x.slug === tab) && !isPage(repoKind(repo), tab)) return <Navigate to="/$repo/$tab" params={{ repo: repo.id, tab: first.slug }} search={{}} replace />;
  // The windows stand in one place whatever the page behind them is, so one stays open while the first repository is added.
  return (
    <div className="kl-app flex h-full flex-col">
      {repo ? (
        <>
          <Header repos={data.repos} open={repo} tabs={tabs} />
          {tab && !phone && (
            <div className="kl-tab-bar shrink-0 border-b border-bd-soft bg-chrome px-3">
              <TabStrip open={{ repo: repo.id, tab }} tabs={tabs} repos={data.repos} />
            </div>
          )}
          <main className="flex min-h-0 flex-1 flex-col px-4 pt-2 pb-4 phone:px-3">
            <Banners open={repo} hasAlerts={tab === "dashboard"} />
            <div className="min-h-0 flex-1">{tab && <TabHost key={JSON.stringify([styles, look, rowHeight, icons])} open={{ repo: repo.id, tab }} tabs={tabs} />}</div>
          </main>
          {phone && <BottomBar tabs={tabs} open={repo} />}
          <ThingHost />
          <Unlock />
        </>
        // An address that names nothing here leads to the first repository.
      ) : data.repos.length ? <Navigate to="/" search={{}} replace /> : <NoRepository />}
      {isTheming && <Suspense fallback={null}><ThemeDock /></Suspense>}
      <PanelHost />
      <JobPanelHost />
      <ConfirmHost />
      <ProNotice onEnter={enterLicence} />
      <DocsHost />
    </div>
  );
}
