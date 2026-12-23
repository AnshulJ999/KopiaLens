import { useQuery } from "@tanstack/react-query";
import { useParams, useRouteContext } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import { tabsOf } from "@/address/places";
import { appQuery, repoKind } from "@/data/app";
import { SetupNeeded } from "@/dev/Foundation";
import { useStyles } from "@/format/styles";
import { useAppearance } from "@/look/appearance";
import { useDesign } from "@/look/design";
import { useIsPhone } from "@/look/layout";
import { JobPanelHost } from "@/panels/job/JobPanel";
import { ThingHost } from "@/panels/thing/ThingPanel";
import { ConfirmHost } from "@/ui/confirm/ConfirmHost";
import { PanelHost } from "@/ui/panel/open";
import { ProNotice } from "@/ui/pro";
import { DocsHost } from "@/panels/help/docs/Docs";
import { Banners } from "./Banners";
import { Unlock } from "./Unlock";
import { Header } from "./Header";
import { BottomBar } from "./PhoneNav";
import { TabStrip } from "./strip/TabStrip";
import { TabHost } from "./TabHost";

export function App() {
  const { t } = useTranslation("shell");
  const { app } = useRouteContext({ from: "__root__" });
  const { data } = useQuery({ ...appQuery, enabled: app !== null });
  const { repo: open, tab } = useParams({ strict: false });
  const styles = useStyles();
  const phone = useIsPhone();
  // Tables measure their text and rows once, so what changes those builds them again.
  const look = useAppearance(({ density, densityPct, font }) => `${density} ${densityPct} ${font}`);
  const rowHeight = useDesign("rowheight", "30");
  const icons = useDesign("fileicons", "setting");
  if (!data) return <SetupNeeded />;
  const repo = data.repos.find((r) => r.id === open);
  if (!repo) return <p className="grid h-full place-items-center text-sm text-muted">{t("noRepos")}</p>;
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
      <ProNotice />
      <DocsHost />
    </div>
  );
}
