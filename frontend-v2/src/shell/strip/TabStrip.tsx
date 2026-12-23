import { Menu } from "@base-ui/react/menu";
import { CaretDown, Pause, Warning } from "@phosphor-icons/react";
import { Link } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";
import type { Place, Tab } from "@/address/places";
import { api } from "@/api/client";
import type { Repo } from "@/data/app";
import { queryClient } from "@/data/client";
import { resumeBackups } from "@/data/engine";
import { type Freshness, freshnessQuery, hasNews } from "@/data/freshness";
import { useRepoLabel } from "@/data/repoNames";
import * as format from "@/format/format";
import { cn } from "@/ui/cn";
import { FitParts } from "@/ui/fit/FitParts";
import { useFit } from "@/ui/fit/useFit";
import { notify, notifyFailure } from "@/ui/notice";
import { testId } from "@/ui/testids";
import { planStrip } from "./plan";
import { CHIP, Chip, Dot, StatusPopover, TONE, toneOf, useAge, useRepoStatus } from "./RepoStatus";

const TAB = "shrink-0 rounded-[0.4375rem] px-3 py-1.5 text-sm whitespace-nowrap";

interface Props {
  open: Place;
  tabs: readonly Tab[];
  repos: readonly Repo[];
}

/** The tabs, and beside them how current each repository is. One row at every width (plan.ts). */
export function TabStrip({ open, tabs, repos }: Props) {
  const { t } = useTranslation("shell");
  const { known, paused, backupsUntil, worst, summary } = useRepoStatus(repos);
  const age = useAge();
  const [fit, row] = useFit();

  const repoLabel = useRepoLabel();
  const label = (f: Freshness) => repoLabel(f.repo);
  const tabName = (slug: string) => t(`tabs.${slug}` as "tabs.dashboard");

  const plan = planStrip(fit, {
    tabs: tabs.map((x) => x.slug), openTab: open.tab,
    repos: known.map((f) => ({ id: f.repo, news: hasNews(f) })), openRepo: open.repo, pauses: paused,
  });
  const of = (id: string) => known.find((f) => f.repo === id) as Freshness;


  const words = (f: Freshness, form: "full" | "short") => {
    if (f.error) return t("chip.error", { name: label(f) });
    const parts = [label(f), ...(form === "full" ? [age(f)] : []), ...(f.pending ? [t("status.queued")] : [])];
    return parts.join(" · ");
  };
  const resume = {
    indexing: () => api.post("/api/index/resume").then(() => queryClient.invalidateQueries({ queryKey: freshnessQuery.queryKey })),
    backups: () => resumeBackups(null).then(() => notify(t("chip.backupsResumed"))),
  };

  const pauseTip = { indexing: undefined, backups: backupsUntil ? t("chip.backupsPausedUntil", { when: format.time(backupsUntil).shown }) : t("chip.backupsPausedTip") };
  const pauseChip = (what: "indexing" | "backups", form: "full" | "short") => (
    <span className={cn(CHIP, TONE.warn)} title={pauseTip[what]}>
      <Pause size={12} weight="bold" />{t(`chip.${what}Paused`)}
      {form === "full" && <> · <button type="button" className="tap underline" onClick={() => void resume[what]().catch(notifyFailure)}>{t("chip.resume")}</button></>}
    </span>
  );
  const dot = <Dot tone={worst} />;

  return (
    <nav ref={row} className={cn("relative flex h-11 shrink-0 items-center gap-1.5 overflow-hidden", !fit.room && "invisible")}>
      {plan.tabs.map((slug) => (
        <Link
          key={slug}
          to="/$repo/$tab"
          params={{ repo: open.repo, tab: slug }}
          data-testid={testId.tab(slug)}
          className={cn("tap", TAB, "hover:bg-hover data-[status=active]:bg-tab-on data-[status=active]:font-medium data-[status=active]:text-tab-on-fg")}
        >
          {tabName(slug)}
        </Link>
      ))}
      {plan.moreTabs.length > 0 && (
        <Menu.Root>
          <Menu.Trigger data-testid="more-tabs" className={cn(TAB, "inline-flex items-center gap-1 hover:bg-hover data-popup-open:bg-hover")}>{t("chip.more")}<CaretDown size={12} /></Menu.Trigger>
          <Menu.Portal>
            <Menu.Positioner side="bottom" align="start" sideOffset={4} className="z-50">
              <Menu.Popup className="kl-pop min-w-40 rounded-lg border border-bd bg-surface py-1 text-sm shadow-lg outline-none">
                {plan.moreTabs.map((slug) => (
                  <Menu.Item key={slug} className="block px-3 py-1.5 outline-none data-highlighted:bg-hover"
                    render={<Link to="/$repo/$tab" params={{ repo: open.repo, tab: slug }} data-testid={testId.tab(slug)}>{tabName(slug)}</Link>} />
                ))}
              </Menu.Popup>
            </Menu.Positioner>
          </Menu.Portal>
        </Menu.Root>
      )}

      <div className="ml-auto flex shrink-0 items-center gap-1.5" data-testid="repo-chips">
        {plan.one ? (
          <StatusPopover of={known} openRepo={open.repo} chip={<Chip tone={worst} aria-label={summary}>{dot}{plan.one === "full" ? summary : known.length}</Chip>} />
        ) : (
          <>
            {paused.map((what) => plan.pauses !== "none" && <span key={what}>{pauseChip(what, plan.pauses)}</span>)}
            {plan.repos.map(({ id, form }) => (
              <StatusPopover key={id} of={[of(id)]} openRepo={open.repo}
                chip={<Chip tone={toneOf(of(id))}>{of(id).error && <Warning size={12} />}{words(of(id), form)}</Chip>} />
            ))}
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
