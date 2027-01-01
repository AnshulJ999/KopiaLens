import { CheckCircle, CircleNotch, HourglassMedium, type Icon, Warning, Wrench } from "@phosphor-icons/react";
import { useTranslation } from "react-i18next";
import { openTab } from "@/address/view";
import { type Job, jobsQuery, percentOf } from "@/data/jobs";
import { folderOf } from "@/data/owners";
import { useRepoLabel } from "@/data/repoNames";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { openJob } from "@/panels/job/job";
import { waitingText } from "@/panels/job/waiting";
import { cn } from "@/ui/cn";
import { Note } from "@/ui/parts";
import type { Run } from "../facts/runs";
import type { CardProps } from "./cards";

interface Item { id: string; at: number; icon: Icon; tone: string; text: string; detail: string | null; open: () => void }

/** Backups of one repository that began this soon after each other were one round of its schedule. */
const ROUND = 10 * 60_000;
const SHOWN = 7;

/** Newest first, as `runs` is. Only as many rounds as the card can show. */
function roundsOf(runs: readonly Run[]): Run[][] {
  const rounds: Run[][] = [];
  for (const run of runs) {
    const round = rounds.at(-1);
    const last = round?.at(-1);
    if (round && last && last.at - run.at < ROUND) round.push(run);
    else if (rounds.length === SHOWN) break;
    else rounds.push([run]);
  }
  return rounds;
}

const OF_JOB = (job: Job): Pick<Item, "icon" | "tone"> => {
  if (job.in_line) return { icon: HourglassMedium, tone: "text-muted" };
  if (job.state === "running") return { icon: CircleNotch, tone: "text-muted animate-spin" };
  return job.state === "failed" || job.errors > 0 ? { icon: Warning, tone: "text-danger" } : { icon: Wrench, tone: "text-muted" };
};

/** What happened last, backups and KopiaLens's own jobs alike. */
export function Recent({ places, runs, now }: CardProps) {
  const { t } = useTranslation("overview");
  const label = useRepoLabel();
  const { data: jobs = [] } = useTabQuery(jobsQuery);
  const backups = [...runs].flatMap(([repo, all]) => roundsOf(all).map((round): Item => {
    const [first] = round;
    // The same folder can be backed up twice within one round.
    const folders = new Set(round.map((r) => r.source)).size;
    const added = round.every((r) => r.added !== null) ? round.reduce((sum, r) => sum + (r.added ?? 0), 0) : null;
    const what = folders === 1 && first ? folderOf(first.source) : t("folders", { count: folders });
    return {
      id: `${repo}${first?.at}`, at: first?.at ?? 0, icon: CheckCircle, tone: "text-ok", text: t("recent.backedUp", { what, repo: label(repo) }),
      detail: added === null ? null : added ? t("recent.added", { size: format.size(added) }) : t("recent.nothingNew"),
      open: () => openTab(repo, "snapshots", folders === 1 && first ? { source: first.source } : {}),
    };
  }));
  // A backup shows once it is a snapshot, so its job isn't told as well.
  const done = jobs.filter((j) => !j.dry && j.kind !== "snapshot_create").map((job): Item => {
    const percent = percentOf(job);
    return {
      id: job.job_id, at: (job.finished || job.created || 0) * 1000, ...OF_JOB(job), text: job.label ? `${job.kind_label}: ${job.label}` : job.kind_label,
      detail: job.in_line ? waitingText(job.in_line) : job.state === "running" ? percent === null ? t("recent.running") : `${percent}%` : job.repo ? label(job.repo) : null, open: () => openJob(job.job_id),
    };
  });
  const items = [...backups, ...done].toSorted((a, b) => b.at - a.at).slice(0, SHOWN);
  if (!runs.size && places.some((p) => p.isLoading || p.sources?.length || p.isNew)) return <Note className="kl-late py-1">{t("recent.reading")}</Note>;
  if (!items.length) return <Note className="py-1">{t("recent.none")}</Note>;
  return (
    <ul>
      {items.map(({ id, at, icon: ItemIcon, tone, text, detail, open }) => (
        <li key={id} className="border-b border-bd-soft last:border-b-0">
          <button type="button" onClick={open} className="flex w-full items-center gap-2.5 rounded px-1 py-1.5 text-left text-xs hover:bg-hover touch:min-h-11">
            <ItemIcon size={14} className={cn("shrink-0", tone)} />
            <span className="min-w-0 flex-1 truncate phone:[overflow-wrap:anywhere] phone:whitespace-normal" title={text}>{text}</span>
            {detail && <span className="shrink-0 text-muted tabular-nums phone:hidden">{detail}</span>}
            <span title={format.moment(at / 1000)} className="w-24 shrink-0 text-right text-muted">{format.ago(Math.min(at, now) / 1000, now)}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}
