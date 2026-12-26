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
import { type Job, jobsQuery, type PendingIndex, pendingQuery, percentOf, useSeenJobs, worthShowing } from "@/data/jobs";
import { helpQuery, versionName } from "@/data/help";
import { mountsQuery } from "@/data/mounts";
import { useRepoLabel } from "@/data/repoNames";
import { useNow } from "@/look/now";
import { openTab } from "@/address/view";
import { showUpdate } from "@/panels/help/Update";
import { openJob } from "@/panels/job/job";
import { waitingText } from "@/panels/job/waiting";
import { MountList } from "@/panels/mounts/MountList";
import { cn } from "@/ui/cn";
import { notifyFailure, notifyWarning } from "@/ui/notice";

type ChipId = "newer" | "jobs" | "pending" | "updated" | "mounts";

/** What the header reports: a newer KopiaLens, jobs, index updates that wait, newer data that is held back, and mounted snapshots. */
export interface HeaderNews {
  ids: ChipId[];
  jobs: Job[];
  pending: PendingIndex[];
  mounted: number;
  /** The repository of the first of them. */
  mountedIn: string;
  /** The version that is out. */
  newer: string;
  open: Repo;
}

export function useHeaderNews(open: Repo): HeaderNews {
  const { data: all = [], dataUpdatedAt } = useQuery(jobsQuery);
  const { data: pending = [] } = useQuery(pendingQuery);
  const { data: mounts = [] } = useQuery(mountsQuery);
  const mounted = mounts.length;
  const { data: newer = "" } = useQuery({ ...helpQuery, select: ({ update }) => (update.available && !update.skipped ? versionName({ version: update.latest ?? "", beta: update.latest_beta }) : "") });
  const waiting = useHeld((s) => s.waiting);
  const jobs = worthShowing(all, useSeenJobs(), dataUpdatedAt);
  const ids: ChipId[] = [
    ...(jobs.length ? ["jobs" as const] : []), ...(pending.length ? ["pending" as const] : []), ...(waiting ? ["updated" as const] : []), ...(newer ? ["newer" as const] : []), ...(mounted ? ["mounts" as const] : []),
  ];
  return { ids, jobs, pending, mounted, mountedIn: mounts[0]?.repo ?? open.id, newer, open };
}

const TONE = {
  warn: "border-warn-bd bg-warn-bg text-warn",
  danger: "border-danger-bd bg-danger-bg text-danger",
  ok: "border-ok-bd bg-ok-bg text-ok",
  plain: "border-bd bg-surface",
} as const;
type Tone = keyof typeof TONE;
const CHIP = "tap inline-flex h-8 shrink-0 items-center gap-1.5 rounded border px-2.5 text-xs whitespace-nowrap";

const Chip = ({ tone, className, ...rest }: ComponentProps<"button"> & { tone: Tone }) => <button type="button" {...rest} className={cn(CHIP, TONE[tone], className)} />;
/** How one job is going, and several: the first of these that is true of any. */
const LOOKS = ["wrong", "runs", "waits"] as const;
type Look = (typeof LOOKS)[number];
const lookOf = (job: Job): Look => (job.state !== "running" ? "wrong" : job.in_line ? "waits" : "runs");
const lookOfAll = (jobs: readonly Job[]): Look => LOOKS.find((look) => jobs.some((j) => lookOf(j) === look)) ?? "runs";
const DOT: Record<Look, string> = { wrong: "bg-danger", runs: "animate-pulse bg-warn", waits: "border border-current" };
const TONE_OF: Record<Look, Tone> = { wrong: "danger", runs: "warn", waits: "plain" };
const Dot = ({ look }: { look: Look }) => <span className={cn("size-1.5 shrink-0 rounded-full", DOT[look])} />;

const share = (job: Job): string => { const percent = percentOf(job); return job.in_line ? waitingText(job.in_line) : percent === null ? "" : `${percent}%`; };

function useNewsWords({ jobs, open }: HeaderNews) {
  const { t } = useTranslation("shell");
  const label = useRepoLabel();
  const how = (j: Job) => t(j.in_line ? "jobs.waiting" : j.state === "running" ? "jobs.running" : j.state === "failed" ? "jobs.failed" : "jobs.errors", { what: j.kind_label });
  const countOf = (state: Job["state"]) => jobs.filter((j) => j.state === state).length;
  const waiting = jobs.filter((j) => j.in_line).length;
  const running = countOf("running") - waiting;
  const summary = [
    ...(running ? [t("jobs.countRunning", { count: running })] : []),
    ...(waiting ? [t("jobs.countWaiting", { count: waiting })] : []),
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
  if (reason === "all") return t("pending.all");
  const left = Math.max(0, Math.round(due - now / 1000));
  return left ? t("pending.in", { time: `${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}` }) : t("pending.starting");
}

function UpdateNow({ of: { reason, repo } }: { of: PendingIndex }) {
  const { t } = useTranslation("shell");
  if (reason === "first" || reason === "all") return null;
  const start = async () => {
    const answer = await api.post("/api/index/pending/run", undefined, { query: { repo } }) as { started?: boolean; reason?: string };
    if (answer.started === false && answer.reason && answer.reason !== "already up to date") notifyWarning(t("pending.queued", { reason: answer.reason }));
    await Promise.all([pendingQuery, freshnessQuery].map(({ queryKey }) => queryClient.invalidateQueries({ queryKey })));
  };
  return <button type="button" className="tap underline" onClick={() => void start().catch(notifyFailure)}>{t("pending.now")}</button>;
}

const Heading = ({ children }: { children: ReactNode }) => <p className="border-b border-bd-soft px-3 pt-1 pb-1.5 text-(length:--fs-xs) text-muted">{children}</p>;

const LINE = "flex w-full px-3 py-1.5 text-left hover:bg-hover touch:py-3";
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
              <Dot look={lookOf(j)} /><span className="min-w-0 flex-1 truncate">{j.label}</span>
              <span className="pl-3 text-muted tabular-nums">{j.state === "running" ? share(j) : t(j.state === "failed" ? "jobs.shortFailed" : "jobs.shortErrors")}</span>
            </Popover.Close>
          ))}
        </section>
      )}
      {ids.includes("pending") && (
        <section>
          <Heading>{t("pending.title")}</Heading>
          {news.pending.map((p) => (
            <p key={p.repo} title={t(p.reason === "first" || p.reason === "all" ? "pending.firstTip" : "pending.tip")} className="flex items-center gap-3 px-3 py-1.5 whitespace-nowrap touch:py-3">
              <span className="font-medium" translate="no">{words.label(p.repo)}</span><span className="flex-1 text-muted tabular-nums"><Countdown of={p} /></span><UpdateNow of={p} />
            </p>
          ))}
        </section>
      )}
      {ids.includes("updated") && (
        <Popover.Close onClick={loadWaiting} className={LINE}>{t("updated.line")} · {t("updated.reload")}</Popover.Close>
      )}
      {ids.includes("newer") && <Popover.Close onClick={showUpdate} title={t("newer.tip", { version: news.newer })} className={LINE}>{t("newer.chip")}</Popover.Close>}
      {ids.includes("mounts") && <Popover.Close onClick={() => openTab(news.mountedIn, "tasks")} className={LINE}>{t("mounts.show", { count: news.mounted })}</Popover.Close>}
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
  if (id === "newer") return <Chip tone="ok" title={t("newer.tip", { version: news.newer })} data-testid="update-chip" onClick={showUpdate}>{t("newer.chip")}</Chip>;
  if (id === "mounts") {
    return (
      <Popover.Root>
        <Popover.Trigger render={<Chip tone="plain" title={t("mounts.tip")} data-testid="mount-chip">{t("mounts.chip", { count: news.mounted })}<CaretDown size={12} /></Chip>} />
        <Popover.Portal>
          <Popover.Positioner side="bottom" align="end" sideOffset={6} collisionPadding={8} className="z-40">
            <Popover.Popup className="kl-pop w-[52rem] max-w-[92vw] overflow-auto rounded-lg shadow-lg outline-none"><MountList /></Popover.Popup>
          </Popover.Positioner>
        </Popover.Portal>
      </Popover.Root>
    );
  }
  if (id === "pending") {
    const [only, ...others] = news.pending;
    if (only && !others.length) {
      return <span title={t(only.reason === "first" ? "pending.firstTip" : "pending.tip")} className={cn(CHIP, TONE.warn, "tabular-nums")}><span>{words.elsewhere(only)}<Countdown of={only} /></span><UpdateNow of={only} /></span>;
    }
    return <Opens news={news} ids={[id]} chip={<Chip tone="warn" data-testid="pending-chip">{t("pending.several", { count: news.pending.length })}<CaretDown size={12} /></Chip>} />;
  }
  const [only, ...others] = news.jobs;
  const look = lookOfAll(news.jobs);
  if (only && !others.length) {
    return (
      <Chip tone={TONE_OF[look]} title={`${words.how(only)} ${t("jobs.open")}`} data-testid="job-chip" onClick={() => openJob(only.job_id)}>
        <Dot look={look} /><span className="max-w-44 truncate">{only.label}</span><span className="tabular-nums">{share(only)}</span>
      </Chip>
    );
  }
  return <Opens news={news} ids={[id]} chip={<Chip tone={TONE_OF[look]} data-testid="jobs-chip"><Dot look={look} />{words.summary}<CaretDown size={12} /></Chip>} />;
}

export const RestChip = ({ news, ids }: { news: HeaderNews; ids: readonly string[] }) => (
  <Opens news={news} ids={ids} chip={<Chip tone="plain" data-testid="chip-more">+{ids.length}<CaretDown size={12} /></Chip>} />
);

/** On a phone: one small chip for all of it. */
export function NewsDot({ news }: { news: HeaderNews }) {
  const { t } = useTranslation("shell");
  if (!news.ids.length) return null;
  const look = news.pending.length && lookOfAll(news.jobs) === "waits" ? "runs" : lookOfAll(news.jobs);
  const count = news.jobs.length + news.pending.length + news.ids.filter((id) => id === "updated" || id === "newer" || id === "mounts").length;
  const calm = !news.jobs.length && !news.pending.length;
  return <Opens news={news} ids={news.ids} chip={<Chip tone={calm ? "plain" : TONE_OF[look]} aria-label={t("header.news", { count })} data-testid="news" className="h-7 px-2"><Dot look={look} />{count}</Chip>} />;
}
