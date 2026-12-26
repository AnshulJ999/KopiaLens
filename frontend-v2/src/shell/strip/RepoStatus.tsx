import { Popover } from "@base-ui/react/popover";
import { Pause as PauseIcon } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { openRepo } from "@/address/view";
import type { ComponentProps, ReactElement } from "react";
import { useTranslation } from "react-i18next";
import { useBackupsLine } from "@/actions/backupsLine";
import { api } from "@/api/client";
import type { Repo } from "@/data/app";
import { queryClient } from "@/data/client";
import { engineQuery, resumeBackups } from "@/data/engine";
import { type Freshness, freshnessQuery, hasNews, isLate } from "@/data/freshness";
import { startAllIndexes, startIndex } from "@/data/indexStatus";
import * as format from "@/format/format";
import { i18next } from "@/text/i18n";
import { cn } from "@/ui/cn";
import { notify, notifyFailure } from "@/ui/notice";

/** "2h ago" and what stands in its place, in as few letters as a chip has room for. */
export function useAge(): (f: Freshness) => string {
  const { t } = useTranslation("shell");
  return ({ via_server, running, waiting_for_scan, last_index }) => {
    if (via_server) return t("age.browseOnly");
    if (running) return t("age.indexing");
    if (waiting_for_scan) return t("age.waiting");
    if (!last_index) return t("age.never");
    const minutes = Math.max(0, Math.round((Date.now() / 1000 - last_index) / 60));
    if (minutes < 60) return t("age.minutes", { n: minutes });
    const hours = Math.round(minutes / 60);
    return hours < 36 ? t("age.hours", { n: hours }) : t("age.days", { n: Math.round(hours / 24) });
  };
}

export type Tone = "danger" | "warn" | "quiet";
export const toneOf = (f: Freshness): Tone => (f.error ? "danger" : f.pending || isLate(f) ? "warn" : "quiet");

export const CHIP = "inline-flex shrink-0 items-center gap-1 rounded border px-1.5 py-0.5 text-xs whitespace-nowrap";
export const TONE: Record<Tone, string> = {
  danger: "border-danger-bd bg-danger-bg text-danger",
  warn: "border-warn-bd text-warn",
  quiet: "border-bd-soft text-muted hover:border-bd",
};
export const Chip = ({ tone, className, ...rest }: ComponentProps<"button"> & { tone: Tone }) => (
  <button type="button" {...rest} className={cn("tap", CHIP, TONE[tone], className)} />
);
export const Dot = ({ tone }: { tone: Tone }) => (
  <span className={cn("size-2 rounded-full", { danger: "bg-danger", warn: "bg-warn", quiet: "bg-ok" }[tone])} />
);

/** Every repository's state, and what one chip would say about them all. */
export function useRepoStatus(repos: readonly Repo[]) {
  const { t } = useTranslation("shell");
  const { data } = useQuery(freshnessQuery);
  const demos = new Set(repos.filter((r) => r.demo).map((r) => r.id));
  const known = (data?.repos ?? []).filter((f) => !demos.has(f.repo));
  const { data: engine } = useQuery({ ...engineQuery, select: (s) => s.pause });
  const paused = [...(data?.pause?.paused ? ["indexing" as const] : []), ...(engine?.on ? ["backups" as const] : [])];
  const problems = known.filter((f) => f.error).length;
  const worst: Tone = problems ? "danger" : paused.length || known.some(hasNews) ? "warn" : "quiet";
  const summary = [t("chip.repos", { count: known.length }), ...(problems ? [t("chip.problems", { count: problems })] : [])].join(" · ");
  return { known, paused, backupsUntil: engine?.until ?? null, worst, summary };
}

type Pause = "indexing" | "backups";
const RESUME = {
  indexing: () => api.post("/api/index/resume").then(() => queryClient.invalidateQueries({ queryKey: freshnessQuery.queryKey })),
  backups: () => resumeBackups(null).then(() => notify(i18next.t("shell:chip.backupsResumed"))),
};
export const resume = (what: Pause): void => void RESUME[what]().catch(notifyFailure);

/** What waits, where one chip stands for everything. */
function PauseRows({ of }: { of: readonly Pause[] }) {
  const { t } = useTranslation("shell");
  return of.map((what) => <p key={what} className="flex items-center gap-2 py-2 text-xs text-warn first:pt-0 last:pb-0"><PauseIcon size={12} weight="bold" /><span className="flex-1">{t(`chip.${what}Paused`)}</span><button type="button" className="tap underline" onClick={() => resume(what)}>{t("chip.resume")}</button></p>);
}

const BUTTON = "tap h-(--ctl-h) rounded-md border border-bd px-2.5 text-xs hover:bg-hover";

/** Who backs the repository up, in the words of the Dashboard's chip. */
function BackupsLine({ repo }: { repo: string }) {
  const line = useBackupsLine(repo);
  return line && <p title={line.tip} data-field="backups" className={cn("mt-0.5 text-xs text-muted", line.tone === "warn" && "text-warn", line.tone === "danger" && "text-danger")}>{line.text}</p>;
}

/** What the app knows about one repository, with what can be done about it. */
function RepoLine({ f, open }: { f: Freshness; open: boolean }) {
  const { t } = useTranslation("shell");
  const age = useAge();
  const indexNow = () => startIndex(f.repo).then(() => notify(t("status.started", { name: f.name })), notifyFailure);
  return (
    <div className="py-2 first:pt-0 last:pb-0" data-field={`repo-${f.repo}`}>
      <p className="font-medium" translate="no">{f.name}</p>
      <p className="mt-0.5 text-xs text-muted">
        {f.last_index && !f.running ? t("status.indexed", { when: format.ago(f.last_index) }) : f.last_index || f.running || f.via_server || f.waiting_for_scan ? age(f) : t("index.never")}
        {f.pending && ` · ${t("status.queued")}`}
      </p>
      {f.kind !== "backblaze" && <BackupsLine repo={f.repo} />}
      {f.error && <p className="mt-1 text-xs break-words text-danger">{f.error}</p>}
      <div className="mt-1.5 flex gap-1.5 touch:my-3 touch:gap-3">
        {!f.via_server && f.kind !== "backblaze" && !f.running && <button type="button" className={BUTTON} onClick={() => void indexNow()}>{t("status.indexNow")}</button>}
        {!open && <button type="button" className={BUTTON} onClick={() => openRepo(f.repo)}>{t("status.switch")}</button>}
      </div>
    </div>
  );
}

/** Every index in one go, where there is more than one. */
function AllIndexes() {
  const { t } = useTranslation("shell");
  const { data: count = 0 } = useQuery({ ...freshnessQuery, select: (s) => s.repos.filter((r) => !r.via_server).length });
  const start = () => startAllIndexes().then((n) => notify(t("status.allStarted", { count: n })), notifyFailure);
  return count > 1 && <div className="py-2 first:pt-0 last:pb-0"><button type="button" data-testid="index-all" className={BUTTON} onClick={() => void start()}>{t("status.indexAll")}</button></div>;
}

/** One chip for every repository, where there is no room for a chip each. */
export function AllReposChip({ repos, open }: { repos: readonly Repo[]; open: string }) {
  const { t } = useTranslation("shell");
  const { known, paused, worst, summary } = useRepoStatus(repos);
  if (!known.length) return null;
  const chip = <Chip tone={worst} aria-label={summary} data-testid="all-repos" className="h-7 px-2"><Dot tone={worst} />{t("chip.repos", { count: known.length })}</Chip>;
  return <StatusPopover of={known} paused={paused} openRepo={open} chip={chip} />;
}

/** A chip that opens the state of one repository, or of several. */
export function StatusPopover({ of, paused = [], openRepo, chip }: { of: readonly Freshness[]; paused?: readonly Pause[]; openRepo: string; chip: ReactElement }) {
  return (
    <Popover.Root>
      <Popover.Trigger render={chip} />
      <Popover.Portal>
        <Popover.Positioner side="bottom" align="end" sideOffset={6} collisionPadding={8} className="z-50">
          <Popover.Popup className={cn("kl-pop max-h-(--available-height) w-72 divide-y divide-bd-soft overflow-auto rounded-lg border border-bd bg-surface p-3 text-sm shadow-lg outline-none")}>
            <PauseRows of={paused} />
            {of.map((f) => <RepoLine key={f.repo} f={f} open={f.repo === openRepo} />)}
            <AllIndexes />
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}
