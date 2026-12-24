import { useQueries } from "@tanstack/react-query";
import { type ReactNode, useEffect, useEffectEvent, useState } from "react";
import { useTranslation } from "react-i18next";
import { closeThing } from "@/address/panel";
import { useWhyOff } from "@/data/permissions";
import { useSourceName } from "@/data/owners";
import * as format from "@/format/format";
import { DryRunBar } from "@/panels/dryRun/DryRun";
import { rememberHeld, startJob } from "@/panels/job/job";
import { PathLine, showDeleteFiles } from "@/panels/remove/DeleteFiles";
import { showDeleteFolder } from "@/panels/remove/DeleteFolder";
import type { Deletion } from "@/panels/remove/deletion";
import { FilesBody, SnapshotRows } from "@/panels/remove/FilesBody";
import { FolderBody } from "@/panels/remove/FolderBody";
import { PathRow } from "@/panels/remove/parts";
import { type FilesDelete, useFilesDelete } from "@/panels/remove/useFilesDelete";
import { type FolderDelete, type Scope, useFolderDelete } from "@/panels/remove/useFolderDelete";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { List, Section } from "@/ui/panel/parts";
import { Callout, Facts, Note } from "@/ui/parts";
import { proAllows, ProMark } from "@/ui/pro";
import { Changes, ManyBody, OneBody } from "./Bodies";
import { diffQuery, isSmart, type Rule, type Thing } from "./data";
import type { Exclusion } from "./exclusion";
import { usePolicyName } from "./names";
import { useExcludeMany } from "./useExcludeMany";
import { useExcludeOne } from "./useExcludeOne";

type Mode = "exclude" | "delete";
interface FrameProps { e: Exclusion; mode: Mode; body: ReactNode; onClose: () => void }

const allows = ({ shape, repo }: Exclusion) => !isSmart(shape) || proAllows("exclude_smart", repo);
/** Folders go by path in every backup; a file by the backup it was picked in. */
const scopeOf = (items: Exclusion["items"]): Scope => {
  const [only, ...others] = items;
  return only && !others.length ? { prefix: only.path, source: null } : { parts: items.map((i) => ({ source: i.folder ? null : i.source, prefix: i.path, folder: i.folder })) };
};
const filesOf = (items: Exclusion["items"]) => items.flatMap((i) => (i.source ? [{ source: i.source, full_path: i.path }] : []));

function Line({ e }: { e: Exclusion }) {
  const { t } = useTranslation("exclude");
  return e.items.length === 1 ? <PathLine paths={e.items.map((i) => i.path)} /> : t("items", { count: e.items.length });
}

/** Enter in a typed rule does what the button does, once the rule has been checked. */
function useEnter(e: Exclusion, go: () => void): void {
  const isDue = e.goesOn && !e.checking;
  const next = useEffectEvent(() => { e.wentOn(); if (e.ready) go(); });
  useEffect(() => { if (isDue) next(); }, [isDue]);
}

function ExcludeGo({ e }: { e: Exclusion }) {
  const { t } = useTranslation(["exclude", "common"]);
  const close = useClosePanel();
  const off = useWhyOff(e.repo, "non_destructive");
  const go = async () => {
    if (!allows(e) || !await ask(e.question())) return;
    if (await startJob("policy_write", e.repo, { writes: e.writes, shape: e.shape }, e.label)) close();
  };
  useEnter(e, () => { if (off === null) void go(); });
  return (
    <>
      {off && <Note className="text-warn">{off}</Note>}
      <Button onClick={close}>{t("common:cancel")}</Button>
      <Button look="primary" data-testid="exclude-go" disabled={!e.ready || off !== null} onClick={() => void go()}>{t("title")}… {isSmart(e.shape) && <ProMark feature="exclude_smart" repo={e.repo} />}</Button>
    </>
  );
}

/** Escape and a click outside happen by accident, and would throw away a rule that took some work. */
function useMayClose({ edited }: Exclusion): (aside: boolean) => boolean | Promise<boolean> {
  const { t } = useTranslation(["exclude", "common"]);
  return (aside) => !aside || !edited || ask({ title: t("leave.ask"), note: t("leave.note"), confirm: t("common:close"), danger: true }).then(Boolean);
}

const JustExclude = ({ e, body, onClose }: FrameProps) => {
  const { t } = useTranslation("exclude");
  const mayClose = useMayClose(e);
  return <Panel id="exclude" size="large" title={t("title")} help={t("help")} docs="exclude" subtitle={<Line e={e} />} onClose={onClose} mayClose={mayClose} footer={{ start: <Note className="phone:hidden">{t("backupFirst")}</Note>, end: <ExcludeGo e={e} /> }}>{body}</Panel>;
};

type Step = 1 | 2 | 3;
const STEPS = ["exclude", "delete", "review"] as const;

const Steps = ({ at }: { at: Step }) => {
  const { t } = useTranslation("exclude");
  return (
    <ol aria-label={t("steps.at", { at })} className="flex shrink-0 items-center gap-1.5 text-faint">
      {STEPS.map((step, i) => <li key={step} aria-current={i + 1 === at ? "step" : undefined} className={cn("flex items-center gap-1.5", i + 1 === at && "font-semibold text-fg", i + 1 < at && "text-muted")}>{i > 0 && <span aria-hidden className="font-normal text-faint">›</span>}{i + 1} {t(`steps.${step}`)}</li>)}
    </ol>
  );
};

function useStill(e: Exclusion, d: Deletion): string {
  const { t } = useTranslation("exclude");
  const sourceName = useSourceName(e.repo);
  const still = d.sources.filter((s) => e.still.includes(s));
  return still.length ? t("still", { sources: still.map(sourceName).join(", ") }) : "";
}

/** Both steps on one page before they run as one job. */
function Review({ e, d, rows }: { e: Exclusion; d: Deletion; rows: ReactNode }) {
  const { t } = useTranslation("exclude");
  const still = useStill(e, d);
  const diffs = useQueries({ queries: e.writes.map((w) => diffQuery(e.repo, w)) });
  return (
    <div className="space-y-4 p-4">
      {still ? <Callout>{still}</Callout> : <p className="text-(length:--fs-xs) font-medium text-ok">{t("noneStill")}</p>}
      <Changes repo={e.repo} writes={e.writes} diffs={diffs} title={t("review.rules")} />
      <Section title={t("steps.delete")}>
        <Facts rows={d.facts} />
        {d.callout && <Callout>{d.callout}</Callout>}
        <List className="max-h-40">{rows}</List>
      </Section>
      <DryRunBar dry={d.dry} repo={e.repo} job={d.job} feature={d.feature} part />
    </div>
  );
}

function ReviewGo({ e, d, onBack }: { e: Exclusion; d: Deletion; onBack: () => void }) {
  const { t } = useTranslation(["exclude", "remove", "common"]);
  const close = useClosePanel();
  const policyName = usePolicyName(e.repo);
  const off = useWhyOff(e.repo, "full");
  const still = useStill(e, d);
  const [busy, setBusy] = useState(false);
  const go = async () => {
    if (!d.job) return;
    const rules = e.writes.map((w) => `${policyName(w.target)}: ${w.add.length === 1 ? w.add[0] : t("rules", { count: w.add.length })}`).join(" · ");
    const yes = await ask({
      title: t("review.ask"), facts: [[t("review.rules"), rules], d.what, ...d.facts], ...(still && { callout: still }), note: `${d.dry.checked ? "" : `${t("remove:noDryRun")} `}${t("review.note")}`,
      confirm: t("both"), danger: true,
    });
    if (!yes) return;
    setBusy(true);
    const id = await startJob("policy_write", e.repo, { writes: e.writes, then: d.job }, d.name);
    setBusy(false);
    if (!id) return d.again();
    // A rule that fails keeps the delete back; the job then offers to run it anyway.
    rememberHeld(id, d.job);
    close();
    closeThing();
  };
  return (
    <>
      {off && <Note className="text-warn">{off}</Note>}
      <Button onClick={onBack}>{t("common:back")}</Button>
      <Button look="danger" data-testid="flow-go" disabled={!d.job || d.dry.running || busy || off !== null} onClick={() => void go()}>{t("both")}…</Button>
    </>
  );
}

function FirstGo({ e, onNext }: { e: Exclusion; onNext: () => void }) {
  const { t } = useTranslation(["exclude", "common"]);
  const close = useClosePanel();
  const folders = e.items.some((i) => i.folder);
  // Nothing backs it up any more, so there is only the delete.
  const justDelete = () => { close(); if (folders) showDeleteFolder(e.repo, scopeOf(e.items)); else showDeleteFiles(e.repo, filesOf(e.items)); };
  const next = () => { if (allows(e)) onNext(); };
  useEnter(e, next);
  return (
    <>
      <Button onClick={close}>{t("common:cancel")}</Button>
      {e.already ? <Button look="danger" data-testid="flow-just-delete" onClick={justDelete}>{t("common:delete")}…</Button>
        : <Button look="primary" data-testid="flow-next" disabled={!e.ready} onClick={next}>{t("nextDelete")}</Button>}
    </>
  );
}

function Flow({ e, body, onClose, at, go, d, deleteBody, rows }: FrameProps & { at: Step; go: (at: Step) => void; d: Deletion; deleteBody: ReactNode; rows: ReactNode }) {
  const { t } = useTranslation(["exclude", "remove", "common"]);
  const mayClose = useMayClose(e);
  const footer = {
    1: { start: !e.already && <Note className="phone:hidden">{t("backupFirst")}</Note>, end: <FirstGo e={e} onNext={() => go(2)} /> },
    2: { start: <Note className="phone:hidden">{t("remove:spaceLater")}</Note>, end: <><Button onClick={() => go(1)}>{t("common:back")}</Button><Button look="primary" data-testid="flow-review" disabled={!d.job} onClick={() => go(3)}>{t("nextReview")}</Button></> },
    3: { start: <Note className="phone:hidden">{t("review.first")}</Note>, end: <ReviewGo e={e} d={d} onBack={() => go(2)} /> },
  }[at];
  return (
    <Panel id="exclude-delete" size="large" title={t("both")} help={t("bothHelp")} docs="delete-files#exclude-and-delete" place={String(at)} onClose={onClose} mayClose={mayClose} footer={footer}
      subtitle={<span className="flex items-center gap-2">{!e.already && <Steps at={at} />}<span className="min-w-0 truncate"><Line e={e} /></span></span>}>
      {at === 1 ? body : at === 2 ? deleteBody : <Review e={e} d={d} rows={rows} />}
    </Panel>
  );
}

function FilesFlow(props: FrameProps) {
  const { e } = props;
  const [at, go] = useState<Step>(1);
  const d: FilesDelete = useFilesDelete(e.repo, filesOf(e.items), {}, at > 1);
  const rows = d.removal ? d.removal.matches.map((m) => <PathRow key={`${m.source}|${m.full_path}`} repo={e.repo} path={m.full_path} source={m.source} sources={m.sources} />) : <SnapshotRows repo={e.repo} snapshots={d.snapshots?.snapshots ?? []} />;
  return <Flow {...props} at={at} go={go} d={d} deleteBody={<FilesBody d={d} />} rows={rows} />;
}

const REVIEWED = 40;
function FolderFlow(props: FrameProps) {
  const { e } = props;
  const [at, go] = useState<Step>(1);
  const d: FolderDelete = useFolderDelete(e.repo, scopeOf(e.items), at > 1);
  const rows = d.plan?.preview.slice(0, REVIEWED).map((f) => <PathRow key={`${f.source}|${f.full_path}`} repo={e.repo} path={f.full_path} size={format.size(f.physical ?? 0)} />);
  return <Flow {...props} at={at} go={go} d={d} deleteBody={<FolderBody d={d} />} rows={rows} />;
}

function Frame(props: FrameProps) {
  if (props.mode === "exclude") return <JustExclude {...props} />;
  return props.e.items.some((i) => i.folder) ? <FolderFlow {...props} /> : <FilesFlow {...props} />;
}

interface Asked { repo: string; opened: number; mode: Mode; onClose: () => void }

function One({ repo, thing, rule, opened, ...rest }: Asked & { thing: Thing; rule?: Rule | undefined }) {
  const e = useExcludeOne(repo, thing, opened, rule);
  return <Frame {...rest} e={e.exclusion} body={<OneBody e={e} />} />;
}
function Many({ repo, things, opened, ...rest }: Asked & { things: readonly Thing[] }) {
  const e = useExcludeMany(repo, things, opened);
  return <Frame {...rest} e={e.exclusion} body={<ManyBody e={e} />} />;
}

let last = 0;

/** Stops backing something up. With "delete", it is also taken out of the snapshots there are. `rule`: the one to start from. */
export function showExclude(repo: string, things: readonly Thing[], mode: Mode = "exclude", rule?: Rule): void {
  const [thing, ...others] = things;
  if (!thing || (mode === "delete" && !proAllows("exclude_delete", repo))) return;
  const opened = ++last;
  showPanel((close) => (others.length ? <Many repo={repo} things={things} opened={opened} mode={mode} onClose={close} /> : <One repo={repo} thing={thing} rule={rule} opened={opened} mode={mode} onClose={close} />));
}
