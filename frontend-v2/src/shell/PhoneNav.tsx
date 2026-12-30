import { Dialog } from "@base-ui/react/dialog";
import {
  Archive, ChartLineUp, ClockCounterClockwise, Database, EyeSlash, FolderOpen, Gauge, Heartbeat, type Icon, List, ListChecks, MagnifyingGlass,
  NotePencil, Prohibit, Queue, Scroll, Shield, Toolbox, TreeStructure, X,
} from "@phosphor-icons/react";
import { TabLink } from "@/address/TabLink";
import { useTabName } from "@/address/tabNames";
import { openRepo } from "@/address/view";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { type Tab, tableOf } from "@/address/places";
import { type Repo, repoKind } from "@/data/app";
import { useAddonButtons } from "@/look/addons";
import { cn } from "@/ui/cn";
import { testId } from "@/ui/testids";
import { BackblazeIndexButton, BackblazeRefreshButton } from "./BackblazeHeader";
import { IndexButton, RefreshButton, SettingsButton, ThemeButton, TimesButton } from "./HeaderButtons";
import { HelpMenu } from "./HelpMenu";

const ICONS: Record<string, Icon> = {
  dashboard: Gauge, sources: FolderOpen, drives: FolderOpen, snapshots: ClockCounterClockwise, tree: TreeStructure, search: MagnifyingGlass, churn: ChartLineUp, excluded: EyeSlash,
  repository: Database, policies: Shield, tools: Toolbox, tasks: ListChecks, logs: Scroll, exclusions: Prohibit, queue: Queue, sessions: Archive, health: Heartbeat,
};

/** Until the side bar has slid away, so that what a button starts finds the page itself. */
const AWAY = 300;

interface Props {
  tabs: readonly Tab[];
  repos: readonly Repo[];
  open: Repo;
}

/** On a phone: everything there is, in a sheet that slides in from the left. */
export function Sidebar({ tabs, repos, open }: Props) {
  const { t } = useTranslation(["shell", "common"]);
  const kind = repoKind(open);
  const name = useTabName(kind);
  const [shown, setShown] = useState(false);
  const close = () => setShown(false);
  const addons = useAddonButtons((s) => s.buttons);
  const row = "flex items-center gap-3 rounded-md px-3 py-2.5 text-sm data-[status=active]:bg-tab-on data-[status=active]:text-tab-on-fg";
  return (
    <Dialog.Root open={shown} onOpenChange={setShown}>
      <Dialog.Trigger aria-label={t("header.menu")} data-testid="sidebar-button" className="grid size-11 shrink-0 place-items-center"><List size={22} /></Dialog.Trigger>
      <Dialog.Portal>
        <Dialog.Backdrop className="kl-dim fixed inset-0 z-40 bg-black/40" />
        <Dialog.Popup data-testid="sidebar" className="kl-from-left fixed inset-y-0 left-0 z-50 flex w-[min(18rem,84vw)] flex-col gap-1 overflow-auto border-r border-bd bg-surface p-2 pb-[env(safe-area-inset-bottom)] outline-none">
          <div className="flex items-center justify-between py-1 pl-3">
            <Dialog.Title className="font-semibold">KopiaLens</Dialog.Title>
            <Dialog.Close aria-label={t("common:close")} className="grid size-11 place-items-center"><X size={18} /></Dialog.Close>
          </div>
          <p className="px-3 pt-1 text-xs text-muted">{t("header.repositories")}</p>
          {repos.map((r) => (
            <button key={r.id} type="button" onClick={() => { openRepo(r.id); close(); }} className={cn("rounded-md px-3 py-2.5 text-left text-sm", r.id === open.id && "bg-sel")} translate="no">{r.name}</button>
          ))}
          <hr className="my-1 border-bd-soft" />
          {tabs.map(({ slug }) => {
            const TabIcon = ICONS[slug] ?? Gauge;
            return <TabLink key={slug} repo={open.id} tab={slug} onClick={close} data-testid={`sidebar-${slug}`} className={row}><TabIcon size={18} />{name(slug)}</TabLink>;
          })}
          {addons.length > 0 && <hr className="my-1 border-bd-soft" />}
          {addons.map(({ id, label, icon: AddonIcon = NotePencil, run }) => (
            <button key={id} type="button" data-testid={`addon-${id}`} className={cn(row, "text-left")} onClick={() => { close(); setTimeout(run, AWAY); }}><AddonIcon size={18} />{label}</button>
          ))}
          <div className="mt-auto flex flex-col gap-3 border-t border-bd-soft px-2 py-3 *:data-[testid=index-button]:h-10 *:data-[testid=index-button]:justify-center">
            {kind === "backblaze" ? <BackblazeIndexButton repo={open.id} /> : !open.demo && <IndexButton repo={open.id} />}
            <div className="flex items-center justify-between">
              <TimesButton />
              <ThemeButton onOpen={close} />
              <HelpMenu onPick={close} />
              <SettingsButton onOpen={close} />
              {kind === "backblaze" ? <BackblazeRefreshButton repo={open.id} /> : <RefreshButton repo={open.id} />}
            </div>
          </div>
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

const FIRST = ["snapshots", "tree", "search", "tasks"];

/** The five tabs used most, in reach of a thumb. */
export function BottomBar({ tabs, open }: { tabs: readonly Tab[]; open: Repo }) {
  const name = useTabName(repoKind(open));
  const { t } = useTranslation("shell");
  const start = tabs.some((x) => x.slug === "dashboard") ? "dashboard" : tableOf(repoKind(open));
  const chosen = [start, ...FIRST].flatMap((slug) => tabs.find((x) => x.slug === slug) ?? []);
  const shown = [...chosen, ...tabs.filter((x) => !chosen.includes(x))].slice(0, 5);
  return (
    <nav aria-label={t("header.mainTabs")} className="flex shrink-0 border-t border-bd bg-surface pb-[env(safe-area-inset-bottom)]">
      {shown.map(({ slug }) => {
        const TabIcon = ICONS[slug] ?? Gauge;
        return (
          <TabLink key={slug} repo={open.id} tab={slug} data-testid={testId.tab(slug)}
            className="flex min-w-0 flex-1 flex-col items-center gap-0.5 py-2 text-(length:--fs-xs) text-muted data-[status=active]:font-medium data-[status=active]:text-fg">
            <TabIcon size={22} /><span className="max-w-full truncate">{name(slug)}</span>
          </TabLink>
        );
      })}
    </nav>
  );
}
