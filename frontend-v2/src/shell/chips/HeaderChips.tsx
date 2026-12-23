import { Popover } from "@base-ui/react/popover";
import { CaretDown } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import type { ComponentProps, ReactElement, ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import type { Repo } from "@/data/app";
import { queryClient } from "@/data/client";
import { loadWaiting, useHeld } from "@/data/held";
import { freshnessQuery } from "@/data/freshness";
import { type Job, jobsQuery, type PendingIndex, pendingQuery, useSeenJobs, worthShowing } from "@/data/jobs";
import { useNow } from "@/look/now";
import { openJob } from "@/panels/job/job";
import { cn } from "@/ui/cn";
import { notifyFailure, notifyWarning } from "@/ui/notice";

type ChipId = "jobs" | "pending" | "updated";

/** What the header reports: jobs, index updates that wait, and newer data that is held back. */
export interface HeaderNews {
  ids: ChipId[];
  jobs: Job[];
  pending: PendingIndex[];
  repos: readonly Repo[];
  open: Repo;
}

export function useHeaderNews(repos: readonly Repo[], open: Repo): HeaderNews {
  const { data: all = [], dataUpdatedAt } = useQuery(jobsQuery);
  const { data: pending = [] } = useQuery(pendingQuery);
  const waiting = useHeld((s) => s.waiting);
  const jobs = worthShowing(all, useSeenJobs(), dataUpdatedAt);
  const ids = [...(jobs.length ? ["jobs" as const] : []), ...(pending.length ? ["pending" as const] : []), ...(waiting ? ["updated" as const] : [])];
  return { ids, jobs, pending, repos, open };
}

const TONE = {
  warn: "border-warn-bd bg-warn-bg text-warn",
  danger: "border-danger-bd bg-danger-bg text-danger",
  ok: "border-ok-bd bg-ok-bg text-ok",
  plain: "border-bd bg-surface",
} as const;
type Tone = keyof typeof TONE;
const CHIP = "tap inline-flex h-8 shrink-0 items-center gap-1.5 rounded-md border px-2.5 text-xs whitespace-nowrap";

const Chip = ({ tone, className, ...rest }: ComponentProps<"button"> & { tone: Tone }) => <button type="button" {...rest} className={cn(CHIP, TONE[tone], className)} />;
const Pulse = ({ on }: { on: boolean }) => <span className={cn("size-1.5 shrink-0 rounded-full", on ? "animate-pulse bg-warn" : "bg-danger")} />;

const share = ({ total, done }: Job): string => (total ? `${Math.round((done / total) * 100)}%` : "");

function useNewsWords({ jobs, repos, open }: HeaderNews) {
  const { t } = useTranslation("shell");
  const label = (id: string) => { const r = repos.find((x) => x.id === id); return r?.short_name || r?.name || id; };
  const how = (j: Job) => t(j.state === "running" ? "jobs.running" : j.state === "failed" ? "jobs.failed" : "jobs.errors", { what: j.kind_label });
  const countOf = (state: Job["state"]) => jobs.filter((j) => j.state === state).length;
  const summary = [
    ...(countOf("running") ? [t("jobs.countRunning", { count: countOf("running") })] : []),
    ...(countOf("failed") ? [t("jobs.countFailed", { count: countOf("failed") })] : []),
    ...(countOf("done") ? [t("jobs.countErrors", { count: countOf("done") })] : []),
  ].join(" · ");
  return { label, how, summary, elsewhere: (p: PendingIndex) => (p.repo === open.id ? "" : `${label(p.repo)} · `) };
}

/** "Index update in 1:30" */
function Countdown({ of: { reason, due } }: { of: PendingIndex }) {
  const { t } = useTranslation("shell");
  const now = useNow(1000);
  if (reason === "first") return t("pending.first");
  const left = Math.max(0, Math.round(due - now / 1000));
  return left ? t("pending.in", { time: `${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}` }) : t("pending.starting");
}

function UpdateNow({ of: { reason, repo } }: { of: PendingIndex }) {
  const { t } = useTranslation("shell");
  if (reason === "first") return null;
  const start = async () => {
    const answer = await api.post("/api/index/pending/run", undefined, { query: { repo } }) as { started?: boolean; reason?: string };
    if (answer.started === false && answer.reason && answer.reason !== "already up to date") notifyWarning(t("pending.queued", { reason: answer.reason }));
    await Promise.all([pendingQuery, freshnessQuery].map(({ queryKey }) => queryClient.invalidateQueries({ queryKey })));
  };
  return <button type="button" className="tap underline" onClick={() => void start().catch(notifyFailure)}>{t("pending.now")}</button>;
}

const Heading = ({ children }: { children: ReactNode }) => <p className="border-b border-bd-soft px-3 pt-1 pb-1.5 text-(length:--fs-xs) text-muted">{children}</p>;

/** The same news as the chips, written out. */
function Sections({ news, ids }: { news: HeaderNews; ids: readonly string[] }) {
  const { t } = useTranslation("shell");
  const words = useNewsWords(news);
  return (
    <>
      {ids.includes("jobs") && (
        <section>
          <Heading>{t("jobs.title")}</Heading>
          {news.jobs.map((j) => (
            <Popover.Close key={j.job_id} title={words.how(j)} onClick={() => openJob(j.job_id)} className="flex w-full items-center gap-2 px-3 py-1.5 text-left hover:bg-hover touch:py-3">
              <Pulse on={j.state === "running"} /><span className="min-w-0 flex-1 truncate">{j.label}</span>
              <span className="pl-3 text-muted tabular-nums">{j.state === "running" ? share(j) : t(j.state === "failed" ? "jobs.shortFailed" : "jobs.shortErrors")}</span>
            </Popover.Close>
          ))}
        </section>
      )}
      {ids.includes("pending") && (
        <section>
          <Heading>{t("pending.title")}</Heading>
          {news.pending.map((p) => (
            <p key={p.repo} title={t(p.reason === "first" ? "pending.firstTip" : "pending.tip")} className="flex items-center gap-3 px-3 py-1.5 whitespace-nowrap touch:py-3">
              <span className="font-medium" translate="no">{words.label(p.repo)}</span><span className="flex-1 text-muted tabular-nums"><Countdown of={p} /></span><UpdateNow of={p} />
            </p>
          ))}
        </section>
      )}
      {ids.includes("updated") && (
        <Popover.Close onClick={loadWaiting} className="flex w-full px-3 py-1.5 text-left hover:bg-hover touch:py-3">{t("updated.line")} · {t("updated.reload")}</Popover.Close>
      )}
    </>
  );
}

const Opens = ({ chip, news, ids }: { chip: ReactElement; news: HeaderNews; ids: readonly string[] }) => (
  <Popover.Root>
    <Popover.Trigger render={chip} />
    <Popover.Portal>
      <Popover.Positioner side="bottom" align="end" sideOffset={6} collisionPadding={8} className="z-40">
        <Popover.Popup className="kl-pop max-h-(--available-height) max-w-[min(26rem,92vw)] min-w-56 overflow-auto rounded-lg border border-bd bg-surface py-1 text-sm shadow-lg outline-none">
          <Sections news={news} ids={ids} />
        </Popover.Popup>
      </Popover.Positioner>
    </Popover.Portal>
  </Popover.Root>
);

/** One kind of news as a chip: the thing itself when there is one, a list when there are several. */
export function NewsChip({ id, news }: { id: string; news: HeaderNews }) {
  const { t } = useTranslation("shell");
  const words = useNewsWords(news);
  if (id === "updated") {
    return <span className={cn(CHIP, TONE.ok)}>{t("updated.line")}<button type="button" className="tap underline" data-testid="reload-chip" onClick={loadWaiting}>{t("updated.reload")}</button></span>;
  }
  if (id === "pending") {
    const [only, ...others] = news.pending;
    if (only && !others.length) {
      return <span title={t(only.reason === "first" ? "pending.firstTip" : "pending.tip")} className={cn(CHIP, TONE.warn, "tabular-nums")}><span>{words.elsewhere(only)}<Countdown of={only} /></span><UpdateNow of={only} /></span>;
    }
    return <Opens news={news} ids={[id]} chip={<Chip tone="warn" data-testid="pending-chip">{t("pending.several", { count: news.pending.length })}<CaretDown size={12} /></Chip>} />;
  }
  const [only, ...others] = news.jobs;
  if (only && !others.length) {
    const running = only.state === "running";
    return (
      <Chip tone={running ? "warn" : "danger"} title={`${words.how(only)} ${t("jobs.open")}`} data-testid="job-chip" onClick={() => openJob(only.job_id)}>
        <Pulse on={running} /><span className="max-w-44 truncate">{only.label}</span><span className="tabular-nums">{share(only)}</span>
      </Chip>
    );
  }
  const failed = news.jobs.some((j) => j.state !== "running");
  return <Opens news={news} ids={[id]} chip={<Chip tone={failed ? "danger" : "warn"} data-testid="jobs-chip"><Pulse on={!failed} />{words.summary}<CaretDown size={12} /></Chip>} />;
}

export const RestChip = ({ news, ids }: { news: HeaderNews; ids: readonly string[] }) => (
  <Opens news={news} ids={ids} chip={<Chip tone="plain" data-testid="chip-more">+{ids.length}<CaretDown size={12} /></Chip>} />
);

/** On a phone: one small chip for all of it. */
export function NewsDot({ news }: { news: HeaderNews }) {
  const { t } = useTranslation("shell");
  if (!news.ids.length) return null;
  const failed = news.jobs.some((j) => j.state !== "running");
  const count = news.jobs.length + news.pending.length + (news.ids.includes("updated") ? 1 : 0);
  return <Opens news={news} ids={news.ids} chip={<Chip tone={failed ? "danger" : "warn"} aria-label={t("header.news", { count })} data-testid="news" className="h-7 px-2"><Pulse on={!failed} />{count}</Chip>} />;
}
