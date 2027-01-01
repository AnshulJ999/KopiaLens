import { CaretRight, CheckCircle, Circle, CircleNotch } from "@phosphor-icons/react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { queryClient } from "@/data/client";
import { type IndexStatus, indexStatusQuery, percentDone } from "@/data/indexStatus";
import { savePassword } from "@/data/repoAdmin";
import { shortNameNow, useRepoLabel } from "@/data/repoNames";
import * as format from "@/format/format";
import { useDesign } from "@/look/design";
import { showDocs } from "@/panels/help/openDocs";
import { UseKeyLink } from "@/panels/recovery/UseKey";
import { recall, remember } from "@/state/browser";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { Fold } from "@/ui/Fold";
import { HelpButton } from "@/ui/Help";
import { LogView } from "@/ui/LogView";
import { notify, notifyFailure, notifyWarning } from "@/ui/notice";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Pill, Section } from "@/ui/panel/parts";
import { Bar, Callout, Field, Input, Note, Segments } from "@/ui/parts";
import { EVERY, indexLogQuery, useIndexedNow } from "./data";
import { type Stage, STAGES, useIndexWords } from "./words";

const LINES_DRAWN = 400;
const TIME = 9; // "12:34:56 "
/** Timings, prices per folder and raw data: only Raw shows them. */
const NOISE = /^\s*(perf:|policy prices .* (target=|global rollup priced)|.*\{'[a-z_]+': )/;
const STAGE_LINE = /^\s*stage: ([a-z_]+)\s*$/;

/** How full the bar is: the run's own share, or at rest what is indexed. */
function shareOf(status: IndexStatus | undefined): number | null {
  if (status?.building) return percentDone(status);
  return status?.snapshots ? Math.min(100, (status.indexed_snapshots ?? 0) / status.snapshots * 100) : 0;
}

const isStage = (name: string | null | undefined): name is Stage => STAGES.some((s) => s === name);
const stageOf = (status: IndexStatus | undefined): string | null | undefined => status?.progress?.stage ?? status?.stage;

/** Which steps are behind the run, and which one it is in. */
function useStages(status: IndexStatus | undefined) {
  const { t } = useTranslation("indexing");
  const stage = stageOf(status);
  const steps = status?.steps?.filter(isStage) ?? STAGES;
  const at = status?.building && isStage(stage) ? steps.indexOf(stage) : -1;
  const usual = new Map(status?.progress?.stages?.map((s) => [s.name, s.seconds]));
  return steps.map((id, i) => ({ id, name: t(`stages.${id}`), usual: usual.get(id) ?? null, state: at < 0 ? "none" : i < at ? "done" : i === at ? "now" : "next" }) as const);
}

const TONES = { none: undefined, next: undefined, now: "warn", done: "ok" } as const;
function StagePills({ status }: { status: IndexStatus | undefined }) {
  return <div className="flex flex-wrap gap-1.5">{useStages(status).map(({ id, name, state }) => <span key={id} data-stage={id} data-state={state}><Pill tone={TONES[state]}>{name}</Pill></span>)}</div>;
}

/** The same steps under one another, with how long each usually takes. */
function StageList({ status }: { status: IndexStatus | undefined }) {
  const { t } = useTranslation("indexing");
  return (
    <ol className="grid gap-x-6 gap-y-1 text-xs @lg:grid-cols-2">
      {useStages(status).map(({ id, name, usual, state }) => (
        <li key={id} data-stage={id} data-state={state} aria-current={state === "now" ? "step" : undefined} className={cn("flex items-center gap-2 py-0.5", state === "now" ? "font-medium" : "text-muted")}>
          {state === "done" ? <CheckCircle size={15} weight="fill" className="text-ok" /> : state === "now" ? <CircleNotch size={15} className="animate-spin text-warn" /> : <Circle size={15} className="opacity-50" />}
          <span className="flex-1">{name}</span>{usual ? <span className="font-normal text-muted tabular-nums">{t("usually", { time: format.duration(usual) })}</span> : null}
        </li>
      ))}
    </ol>
  );
}

function useWorkerLog(repo: string, since: number, mode: "clean" | "raw") {
  const { t } = useTranslation("indexing");
  const { data, error } = useQuery(indexLogQuery(repo, since));
  const lines = (data?.lines ?? []).flatMap((line) => {
    if (mode === "raw") return [line];
    const said = line.slice(TIME);
    if (NOISE.test(said)) return [];
    const stage = STAGE_LINE.exec(said)?.[1];
    return [isStage(stage) ? line.slice(0, TIME) + t(`stages.${stage}`) : line];
  });
  return { lines: lines.slice(-LINES_DRAWN), trouble: error ? t("noLog", { reason: error.message }) : "" };
}

function WorkerLog({ repo, folded }: { repo: string; folded: boolean }) {
  const { t } = useTranslation(["indexing", "jobs"]);
  const [since] = useState(() => Date.now());
  const [mode, setMode] = useState(() => recall("kl-indexmode", "clean"));
  const [shown, setShown] = useState(!folded);
  const { lines, trouble } = useWorkerLog(repo, since, mode);
  const modes = (
    <Segments value={mode} label={t("indexing:log")} choices={[{ id: "clean", label: t("jobs:clean") }, { id: "raw", label: t("jobs:raw") }]}
      onChoose={(next) => { setMode(next); remember("kl-indexmode", next); }} />
  );
  const name = !folded ? t("indexing:log")
    : <button type="button" aria-expanded={shown} data-testid="index-log-toggle" onClick={() => setShown(!shown)} className="tap flex items-center gap-1"><CaretRight size={12} className={cn("transition-transform", shown && "rotate-90")} />{t("indexing:log")}</button>;
  return (
    <Section title={name} actions={shown && modes} data-testid="index-log">
      <Fold open={shown}>
        <LogView lines={lines} empty={trouble || t("indexing:logWaiting")} className="h-64 phone:h-[45dvh]" />
        {trouble && lines.length > 0 && <Note className="mt-1">{trouble}</Note>}
      </Fold>
    </Section>
  );
}

function Tools({ repo, status }: { repo: string; status: IndexStatus }) {
  const { t } = useTranslation(["indexing", "jobs"]);
  const close = useClosePanel();
  const stage = stageOf(status);
  const reading = !stage || stage === "index";
  const stop = async () => {
    const yes = await ask({ title: t("indexing:stop.title", { repo: shortNameNow(repo) }), callout: t(reading ? "indexing:stop.reading" : "indexing:stop.later"), confirm: t("indexing:stop.confirm"), danger: true });
    if (!yes) return;
    try {
      const { stopped, reason } = await api.post("/api/index/stop", undefined, { query: { repo } }) as { stopped?: boolean; reason?: string };
      if (stopped === false && reason) notifyWarning(t("indexing:stop.failed", { reason }));
      else notify(t(reading ? "indexing:stop.saving" : "indexing:stop.done"));
    } catch (error) {
      notifyFailure(error);
    }
    await queryClient.invalidateQueries({ queryKey: indexStatusQuery(repo).queryKey, exact: true });
  };
  return (
    <>
      <Button look="danger" data-testid="index-stop" onClick={() => void stop()}>{t("jobs:stopButton")}</Button>
      <Button look="quiet" onClick={close}>{t("jobs:background")}</Button>
    </>
  );
}

/** Why a run takes many times as long as it could, and what helps. */
function Slow({ repo, slow }: { repo: string; slow: NonNullable<NonNullable<IndexStatus["progress"]>["slow"]> }) {
  const { t } = useTranslation(["indexing", "connect"]);
  const [password, setPassword] = useState("");
  const save = useMutation({ mutationFn: () => savePassword(repo, password), onSuccess: () => { setPassword(""); notify(t("indexing:slow.saved")); } });
  if (slow.why === "server") return <Callout data-testid="index-slow"><p className="font-medium">{t("indexing:slow.server")}</p><p className="break-words">{slow.said}</p></Callout>;
  return (
    <Callout data-testid="index-slow">
      <p className="font-medium">{t("indexing:slow.password")}</p>
      <p>{t("indexing:slow.passwordNote")}</p>
      <form className="mt-2 flex flex-wrap items-end gap-2" onSubmit={(e) => { e.preventDefault(); if (password) save.mutate(); }}>
        <Field label={t("connect:password")} className="min-w-48 flex-1 text-fg"><Input type="password" value={password} data-testid="index-password" onChange={(e) => setPassword(e.target.value)} /></Field>
        <Button type="submit" className="h-[2.125rem] phone:h-10" disabled={!password || save.isPending}>{t(save.isPending ? "indexing:slow.saving" : "indexing:slow.save")}</Button>
      </form>
      <UseKeyLink repo={repo} name={shortNameNow(repo)} onFound={setPassword} />
      {save.error && <p role="alert" className="mt-1 break-words text-danger">{save.error.message}</p>}
    </Callout>
  );
}

/** A run of the indexer in one place: how far it is, what it is doing, its log, and stopping it. */
function Indexing({ repo: asked, onClose }: { repo: string; onClose: () => void }) {
  const { t } = useTranslation("indexing");
  const repo = useIndexedNow(asked);
  const { data: status } = useQuery({ ...indexStatusQuery(repo), refetchInterval: EVERY });
  const words = useIndexWords(repo, status);
  const label = useRepoLabel();
  const tidy = useDesign<"today" | "tidy">("indexpanel", "today") === "tidy";
  const running = !!status?.building;
  const first = running && !!status.never_indexed;
  return (
    <Panel
      id="indexing"
      size="large"
      title={<><span className="truncate">{t(running ? "title.running" : "title.resting", { repo: label(repo) })}</span>{running && <span className="size-2 shrink-0 animate-pulse rounded-full bg-warn" />}</>}
      beside={<HelpButton label={t("how")} onClick={() => showDocs("indexing")} />}
      subtitle={status ? <span className="whitespace-normal">{words.detail || (running ? t("starting") : "")}</span> : <span className="kl-late whitespace-normal">{t("noAnswer")}</span>}
      tools={running && <Tools repo={repo} status={status} />}
      closeButton={!running}
      onClose={onClose}
    >
      <div className="flex flex-col gap-1.5 border-b border-bd px-4 py-3">
        <Bar value={shareOf(status)} label={t("progress")} />
        <div className="flex flex-wrap items-center gap-x-3 text-xs text-muted">
          <span className="flex-1 tabular-nums" data-field="counts">{words.counts}</span>
          {running && words.lastRead && <span data-field="last-read" className={cn("tabular-nums", words.lastRead.isLong && "text-warn")}>{words.lastRead.text}</span>}
          {running && words.left && <span className="tabular-nums">{words.left}</span>}
        </div>
        {running && status.progress?.slow && <Slow repo={repo} slow={status.progress.slow} />}
        {first && <Note className="flex items-center gap-1.5" data-testid="index-first-note">{t("firstNote")}<HelpButton label={t("firstNoteHelp")} onClick={() => showDocs("indexing", "first-index")} /></Note>}
        {running && !first && <Note data-testid="index-note">{t("closeNote")}</Note>}
        {status?.queued_repo && <Note>{t("queued", { repo: label(status.queued_repo) })}</Note>}
        {status?.error && <p role="alert" className="text-xs break-words text-danger">{status.error}</p>}
      </div>
      <div className="border-b border-bd px-4 py-3">
        <h3 className="mb-1.5 text-(length:--fs-sm) font-semibold">{t("steps")}</h3>
        {tidy ? <StageList status={status} /> : <StagePills status={status} />}
      </div>
      <div className="px-4 py-3"><WorkerLog key={`${repo} ${String(tidy)}`} repo={repo} folded={tidy} /></div>
    </Panel>
  );
}

/** Opens the indexing panel, for the repository that is being indexed if one is. */
export const showIndexing = (repo: string): void => showPanel((close) => <Indexing repo={repo} onClose={close} />);
