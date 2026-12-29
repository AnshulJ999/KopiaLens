import { ContextMenu } from "@base-ui/react/context-menu";
import { Menu } from "@base-ui/react/menu";
import { CaretDown, Pause, Warning } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { TabLink } from "@/address/TabLink";
import { useApartTip } from "@/address/apartTip";
import { useTabName } from "@/address/tabNames";
import { openedApart, openRepo } from "@/address/view";
import { useTranslation } from "react-i18next";
import type { Place, Tab } from "@/address/places";
import { type Repo, repoKind } from "@/data/app";
import { engineQuery } from "@/data/engine";
import { type Freshness, hasNews } from "@/data/freshness";
import { useRepoLabel } from "@/data/repoNames";
import * as format from "@/format/format";
import { cn } from "@/ui/cn";
import { FitParts } from "@/ui/fit/FitParts";
import { useFit } from "@/ui/fit/useFit";
import { savePrefs, usePref } from "@/state/prefs";
import { MENU_POPUP, MenuEntries } from "@/ui/menu/entries";
import { notify, notifyFailure } from "@/ui/notice";
import { testId } from "@/ui/testids";
import { planStrip } from "./plan";
import { CHIP, Chip, Dot, resume, StatusPopover, TONE, toneOf, useAge, useRepoStatus } from "./RepoStatus";

const TAB = "shrink-0 rounded-[0.4375rem] px-3 py-1.5 text-sm whitespace-nowrap";

interface Props {
  open: Place;
  tabs: readonly Tab[];
  repos: readonly Repo[];
}

/** Right-click on the tabs, for the ones that can be dragged into another order. */
function Reorder({ on, children }: { on: boolean; children: ReactNode }) {
  const { t } = useTranslation("shell");
  const order = usePref("tab_order");
  if (!on) return <div className="flex items-center gap-1.5">{children}</div>;
  const reset = () => void savePrefs({ tab_order: [] }).then(() => notify(t("tabOrder.done")), notifyFailure);
  return (
    <ContextMenu.Root>
      <ContextMenu.Trigger className="flex items-center gap-1.5">{children}</ContextMenu.Trigger>
      <ContextMenu.Portal>
        <ContextMenu.Positioner className="z-50" collisionPadding={8}>
          <ContextMenu.Popup className={MENU_POPUP}><MenuEntries entries={[{ heading: t("tabOrder.drag") }, { id: "reset", label: t("tabOrder.reset"), testId: "reset-tab-order", off: Array.isArray(order) && order.length ? null : t("tabOrder.drag"), run: reset }]} /></ContextMenu.Popup>
        </ContextMenu.Positioner>
      </ContextMenu.Portal>
    </ContextMenu.Root>
  );
}

/** The tabs, and beside them how current each repository is. One row at every width (plan.ts). */
export function TabStrip({ open, tabs, repos }: Props) {
  const { t } = useTranslation("shell");
  const { known, paused, backupsUntil, worst, summary } = useRepoStatus(repos);
  const age = useAge();
  const [fit, row] = useFit();

  const repoLabel = useRepoLabel();
  const label = (f: Freshness) => repoLabel(f.repo);
  const { data: running = 0 } = useQuery({ ...engineQuery, select: (s) => s.running_tasks ?? 0 });

  const where = usePref("repo_status");
  const switches = usePref("repo_chip_click") === "switch";
  const apartTip = useApartTip();
  const here = repos.find((r) => r.id === open.repo);
  const kind = here && repoKind(here);
  const nameOf = useTabName(kind);
  const tabName = (slug: string) => nameOf(slug) + (slug === "tasks" && running ? ` (${format.count(running)})` : "");
  const tip = (slug: string) => (kind === "backblaze" && slug !== "dashboard" ? undefined : t(`tabTips.${slug}` as "tabTips.dashboard"));

  const plan = planStrip(fit, {
    tabs: tabs.map((x) => x.slug), openTab: open.tab,
    repos: known.map((f) => ({ id: f.repo, news: hasNews(f) })), openRepo: open.repo, pauses: paused,
  }, where === "one" ? "one" : where === "top" ? "none" : null);
  const of = (id: string) => known.find((f) => f.repo === id) as Freshness;

  // Only kopia's tabs have an order of their own. A tab lands where the one it was dropped on stood.
  const movable = kind === "kopia";
  const [drag, setDrag] = useState<{ from: string; over: string } | null>(null);
  const drop = () => {
    setDrag(null);
    const ids = tabs.map((x) => x.id);
    const idOf = (slug: string | undefined) => tabs.find((x) => x.slug === slug)?.id ?? "";
    const [from, onto] = [idOf(drag?.from), idOf(drag?.over)];
    if (!from || !onto || from === onto) return;
    void savePrefs({ tab_order: ids.filter((id) => id !== from).toSpliced(ids.indexOf(onto), 0, from) }).catch(notifyFailure);
  };


  const words = (f: Freshness, form: "full" | "short") => {
    if (f.error) return t("chip.error", { name: label(f) });
    const parts = [label(f), ...(form === "full" ? [age(f)] : []), ...(f.pending ? [t("status.queued")] : [])];
    return parts.join(" · ");
  };


  const pauseTip = { indexing: undefined, backups: backupsUntil ? t("chip.backupsPausedUntil", { when: format.time(backupsUntil).shown }) : t("chip.backupsPausedTip") };
  const pauseChip = (what: "indexing" | "backups", form: "full" | "short") => (
    <span className={cn(CHIP, TONE.warn)} title={pauseTip[what]}>
      <Pause size={12} weight="bold" />{t(`chip.${what}Paused`)}
      {form === "full" && <> · <button type="button" className="tap underline" onClick={() => resume(what)}>{t("chip.resume")}</button></>}
    </span>
  );
  const dot = <Dot tone={worst} />;

  return (
    <nav ref={row} className={cn("relative flex h-11 shrink-0 items-center gap-1.5 overflow-hidden", !fit.room && "invisible")}>
      <Reorder on={movable}>
        {plan.tabs.map((slug) => (
          <TabLink
            key={slug}
            repo={open.repo}
            tab={slug}
            title={tip(slug)}
            data-testid={testId.tab(slug)}
            draggable={movable}
            onDragStart={(e) => { e.dataTransfer.effectAllowed = "move"; setDrag({ from: slug, over: slug }); }}
            onDragOver={(e) => { if (!drag) return; e.preventDefault(); if (drag.over !== slug) setDrag({ ...drag, over: slug }); }}
            onDrop={(e) => { e.preventDefault(); drop(); }}
            onDragEnd={() => setDrag(null)}
            className={cn("tap", TAB, "hover:bg-hover data-[status=active]:bg-tab-on data-[status=active]:font-medium data-[status=active]:text-tab-on-fg",
              drag?.from === slug && "opacity-50", drag && drag.over === slug && drag.from !== slug && "ring-1 ring-fg")}
          >
            {tabName(slug)}
          </TabLink>
        ))}
      </Reorder>
      {plan.moreTabs.length > 0 && (
        <Menu.Root>
          <Menu.Trigger data-testid="more-tabs" className={cn(TAB, "inline-flex items-center gap-1 hover:bg-hover data-popup-open:bg-hover")}>{t("chip.more")}<CaretDown size={12} /></Menu.Trigger>
          <Menu.Portal>
            <Menu.Positioner side="bottom" align="start" sideOffset={4} className="z-50">
              <Menu.Popup className="kl-pop min-w-40 rounded-lg border border-bd bg-surface py-1 text-sm shadow-lg outline-none">
                {plan.moreTabs.map((slug) => (
                  <Menu.Item key={slug} className="block px-3 py-1.5 outline-none data-highlighted:bg-hover"
                    render={<TabLink repo={open.repo} tab={slug} data-testid={testId.tab(slug)}>{tabName(slug)}</TabLink>} />
                ))}
              </Menu.Popup>
            </Menu.Positioner>
          </Menu.Portal>
        </Menu.Root>
      )}

      <div className="ml-auto flex shrink-0 items-center gap-1.5" data-testid="repo-chips">
        {plan.one ? (
          <StatusPopover of={known} paused={paused} openRepo={open.repo} chip={<Chip tone={worst} aria-label={summary}>{dot}{plan.one === "full" ? summary : known.length}</Chip>} />
        ) : (
          <>
            {paused.map((what) => plan.pauses !== "none" && <span key={what}>{pauseChip(what, plan.pauses)}</span>)}
            {plan.repos.map(({ id, form }) => {
              const says = <>{of(id).error && <Warning size={12} />}{words(of(id), form)}</>;
              const apart = (e: Parameters<typeof openedApart>[0]) => openedApart(e, id);
              if (switches && id !== open.repo) return <Chip key={id} tone={toneOf(of(id))} title={`${t("status.switch")}. ${apartTip}`} onAuxClick={apart} onClick={(e) => { if (!apart(e)) openRepo(id); }}>{says}</Chip>;
              return <StatusPopover key={id} of={[of(id)]} openRepo={open.repo} chip={<Chip tone={toneOf(of(id))} title={apartTip} onAuxClick={apart} onClick={apart}>{says}</Chip>} />;
            })}
            {plan.restRepos.length > 0 && (
              <StatusPopover of={plan.restRepos.map(of)} openRepo={open.repo} chip={<Chip tone="quiet">{t("chip.rest", { count: plan.restRepos.length })}</Chip>} />
            )}
          </>
        )}
      </div>
      <FitParts>
        {tabs.map(({ slug }) => <span key={slug} data-fit={`tab:${slug}`} className={cn(TAB, slug === open.tab && "font-medium")}>{tabName(slug)}</span>)}
        <span data-fit="more" className={cn(TAB, "inline-flex items-center gap-1")}>{t("chip.more")}<CaretDown size={12} /></span>
        {paused.flatMap((what) => (["full", "short"] as const).map((form) => <span key={what + form} data-fit={`pause:${what}:${form}`}>{pauseChip(what, form)}</span>))}
        {known.flatMap((f) => (["full", "short"] as const).map((form) => (
          <span key={f.repo + form} data-fit={`repo:${f.repo}:${form}`} className={CHIP}>{f.error && <Warning size={12} />}{words(f, form)}</span>
        )))}
        <span data-fit="rest" className={CHIP}>{t("chip.rest", { count: known.length })}</span>
        <span data-fit="one:full" className={CHIP}>{dot}{summary}</span>
        <span data-fit="one:dot" className={CHIP}>{dot}{known.length}</span>
      </FitParts>
    </nav>
  );
}
