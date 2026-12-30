import { Check as Tick } from "@phosphor-icons/react";
import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { useRepoLabel } from "@/data/repoNames";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { openJob } from "@/panels/job/job";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { Help } from "@/ui/Help";
import { Loading } from "@/ui/Loading";
import { notifyFailure } from "@/ui/notice";
import { Bar, Check, Note } from "@/ui/parts";
import { List, ListRow, Pill } from "@/ui/panel/parts";
import { pickFolder } from "@/ui/pickFolder";
import { ViewError } from "@/ui/ViewError";
import { driveName, expectedOf, openTool, pathOn, percentOf, type Recovery, recoveriesQuery, step } from "../data";
import { CheckResult, ToolHead } from "../parts";
import { openBackblaze, showLostFiles, showOrder } from "./Lists";
import { useFree } from "./StartPlan";

type State = "done" | "now" | "next" | "failed";
const SIGN: Record<State, string> = { done: "bg-ok-solid text-white", now: "bg-primary text-primary-fg", next: "border border-bd text-muted", failed: "bg-danger-solid text-white" };

function Row({ at, id, state, name, about, side, children }: { at: number; id: string; state: State; name: string; about: ReactNode; side?: ReactNode; children?: ReactNode }) {
  const { t } = useTranslation("tools");
  return (
    <li data-testid={`step-${id}`} data-state={state} className="flex flex-wrap items-start gap-x-3.5 gap-y-2 border-t border-bd-soft px-4 py-3.5 first:border-t-0">
      <span className={cn("grid size-6.5 shrink-0 place-items-center rounded-full text-xs font-semibold", SIGN[state])}>{state === "done" ? <Tick size={13} weight="bold" aria-label={t("recovery.stepDone")} /> : at}</span>
      <div className="min-w-52 flex-1"><p className="text-sm font-medium">{name}</p><div className="mt-0.5 text-xs text-muted">{about}</div></div>
      {side && <div className="flex flex-wrap items-center justify-end gap-2 text-xs phone:w-full phone:justify-start phone:pl-10">{side}</div>}
      {children && <div className="w-full pl-10">{children}</div>}
    </li>
  );
}

/** What couldn't be restored while the rest went on, and why. */
function Aside({ of, again }: { of: Recovery["aside"]; again: ReactNode }) {
  const { t } = useTranslation(["tools", "jobs"]);
  const label = useRepoLabel();
  const why = (a: Recovery["aside"][number]) => (a.why === "partly" ? t("tools:recovery.aside.partly", { missing: format.count(a.missing), files: format.count(a.files) })
    : a.why === "gone" ? t("tools:recovery.aside.gone") : a.why === "other" ? a.said : t(`jobs:notRestored.why.${a.why}`));
  return (
    <div data-testid="recovery-aside" className="mt-2 space-y-1.5">
      <p className="text-xs font-medium text-warn">{t("tools:recovery.aside.title", { count: of.length })}</p>
      <List className="max-h-56">
        {of.map((a) => (
          <ListRow key={`${a.repo} ${a.to}`} title={a.said || undefined} className="flex-wrap">
            <span translate="no" className="min-w-40 flex-1 font-mono break-all">{a.to}</span>
            <span className="min-w-0 text-muted">{label(a.repo)}: {why(a)}</span>
            {a.job !== null && <Button look="quiet" className="h-5.5" onClick={() => { if (a.job) openJob(a.job); }}>{t("tools:recovery.run.output")}</Button>}
          </ListRow>
        ))}
      </List>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">{again}<Note className="min-w-52 flex-1">{t("tools:recovery.aside.about")}</Note></div>
    </div>
  );
}

function Steps({ repo, plan }: { repo: string; plan: Recovery }) {
  const { t } = useTranslation(["tools", "files", "common"]);
  const label = useRepoLabel();
  const free = useFree(plan.target);
  const [busy, setBusy] = useState(false);
  const act = (what: Parameters<typeof step>[1], target?: string) => { setBusy(true); step(plan.id, what, target).catch(notifyFailure).finally(() => setBusy(false)); };
  const { sums, state, target, is_trial: isTrial } = plan;
  const files = (n: number) => t("files:count", { count: n, shown: format.count(n) });
  const button = (id: string, name: string, run: () => void, off = false, look?: "primary" | "quiet") => <Button key={id} data-testid={`recovery-${id}`} {...(look && { look })} disabled={busy || off} onClick={run}>{name}</Button>;
  const isRestored = state === "done";
  const percent = percentOf(plan);
  const theirs = sums.backblaze[1] + sums.newer[1];
  const hasOrder = plan.order_count > 0 && !isTrial;
  const canCheck = isRestored && (!hasOrder || plan.has_arrived);
  const at = (n: number) => (hasOrder ? n : n - 1);
  const move = () => void pickFolder(target).then((path) => { if (path) act("target", path); });
  const part = { drive: plan.drive, day: plan.snapshot, folder: plan.way };
  const isWhole = plan.restored[0] >= plan.to_restore[0];
  // What a running job had to leave out, and what older plans only counted
  const unnamed = plan.not_restored - plan.aside.reduce((sum, a) => sum + a.missing, 0);
  return (
    <ol className="kl-card rounded-lg border border-bd bg-surface" data-testid="recovery-plan-steps">
      <Row at={1} id="target" state="done" name={t(isTrial ? "tools:recovery.run.place" : "tools:recovery.run.drive")}
        about={<><span translate="no" className="break-all">{target}</span>{free !== null && ` · ${t("tools:recovery.run.free", { size: format.size(free) })}`}{!isTrial && /^[A-Z]:\\?$/i.test(plan.top) && target.toLowerCase() !== plan.top.toLowerCase() && <p>{t("tools:recovery.run.letter", { drive: driveName(plan.top) })}</p>}</>}
        side={state !== "running" && plan.finished === null && button("target", t("tools:recovery.run.change"), move)} />
      <Row at={2} id="restore" state={isRestored ? "done" : state === "failed" ? "failed" : "now"} name={t("tools:recovery.steps.kopia", { size: format.size(sums.kopia[1]) })}
        about={state === "failed" ? <span role="alert" className="text-danger">{plan.error ?? t("tools:recovery.run.failed")}</span>
          : state === "running" && plan.now ? <span translate="no" className="break-all">{t("tools:recovery.run.now", { repo: label(plan.now.repo), path: plan.now.to })}</span>
            : state === "stopped" ? t("tools:recovery.run.stopped") : isRestored ? (isWhole ? t("tools:recovery.run.restored", { files: files(plan.to_restore[0]) }) : t("tools:recovery.run.restoredOf", { done: format.count(plan.restored[0]), files: files(plan.to_restore[0]) })) : t("tools:recovery.steps.smallFirst")}
        side={<>
          {!isRestored && <><span className="w-36"><Bar label={t("tools:recovery.run.progress")} value={percent} /></span><span className="w-9 text-right tabular-nums">{percent}%</span></>}
          {state === "running" && plan.job && button("job", t("tools:recovery.run.output"), () => { if (plan.job) openJob(plan.job); }, false, "quiet")}
          {state === "running" ? button("stop", t("tools:stop"), () => act("stop")) : !isRestored && button("restore", t("tools:recovery.run.goOn"), () => act("restore"), false, "primary")}
        </>}>
        {unnamed > 0 && <Note className="text-warn">{t("tools:recovery.run.notRestored", { count: unnamed, shown: format.count(unnamed) })}</Note>}
        {plan.aside.length > 0 && <Aside of={plan.aside} again={state !== "running" && button("again", t("tools:recovery.aside.again"), () => act("again"))} />}
        {plan.outdated[0] > 0 && <Note>{t("tools:recovery.steps.outdated", { count: plan.outdated[0], shown: format.count(plan.outdated[0]) })}</Note>}
        {plan.left[0] > 0 && <Note className="text-warn">{t("tools:recovery.steps.left", { files: files(plan.left[0]), size: format.size(plan.left[1]) })}</Note>}
      </Row>
      {hasOrder && (
        <Row at={3} id="backblaze" state={plan.has_arrived ? "done" : isRestored ? "now" : "next"} name={t("tools:recovery.steps.backblaze", { size: format.size(theirs) })} about={t("tools:recovery.run.order", { target })}
          side={<>
            {button("order", t("tools:recovery.steps.list"), () => showOrder(plan.order, plan.order_count, plan.top))}
            {button("backblaze", t("tools:recovery.order.open"), openBackblaze)}
            <Check checked={plan.has_arrived} data-testid="recovery-arrived" disabled={busy} onChange={(e) => act(e.target.checked ? "arrived" : "not_arrived")}>{t("tools:recovery.run.arrived")}</Check>
          </>} />
      )}
      <Row at={at(4)} id="check" state={plan.checked ? "done" : canCheck ? "now" : "next"} name={t("tools:recovery.steps.check")} about={plan.checked ? t("tools:recovery.run.checkedAt", { when: format.moment(plan.checked.at) }) : t("tools:recovery.run.check", { when: format.moment(plan.at) })}
        side={plan.checking ? <><span className="w-36"><Bar label={t("tools:check.running")} value={sums.all[0] ? Math.min(99, (plan.checking.files ?? 0) / sums.all[0] * 100) : null} /></span><span className="tabular-nums text-muted">{t("tools:check.sofar", { count: plan.checking.files ?? 0, shown: format.count(plan.checking.files ?? 0) })}</span></>
          : button("check", t(plan.checked ? "tools:recovery.run.again" : "tools:recovery.run.checkNow"), () => act("check"), !isRestored, canCheck && !plan.checked ? "primary" : undefined)}>
        {plan.checked && <CheckResult of={plan.checked.result} expected={expectedOf(plan)} outdated={plan.outdated[0]} />}
      </Row>
      {(!isTrial || sums.nowhere[0] > 0) && <Row at={at(5)} id="gone" state={plan.finished !== null ? "done" : plan.checked ? "now" : "next"} name={t(isTrial ? "tools:recovery.run.goneTrial" : "tools:recovery.steps.gone", { size: format.size(sums.nowhere[1]) })} about={t(sums.nowhere[0] ? "tools:recovery.run.gone" : "tools:recovery.steps.nothing")}
        side={sums.nowhere[0] > 0 && button("gone", t("tools:recovery.steps.files", { files: files(sums.nowhere[0]) }), () => showLostFiles(repo, part))} />}
    </ol>
  );
}

/** A recovery that was started, with every step and how far it is. */
export function PlanPage({ repo, id }: { repo: string; id: string }) {
  const { t } = useTranslation(["tools", "common"]);
  const { data, error, refetch } = useTabQuery(recoveriesQuery);
  if (error && !data) return <ViewError title={t("tools:recovery.failed")} error={error} onRetry={() => void refetch()} />;
  if (!data) return <Loading />;
  const plan = data.find((p) => p.id === id);
  if (!plan) return <div className="space-y-3"><ToolHead repo={repo} title={t("tools:recovery.name")} /><Note>{t("tools:recovery.run.unknown")}</Note></div>;
  const name = driveName(plan.top);
  const forget = async () => {
    const yes = await ask({ title: t("tools:recovery.run.askForget"), note: t("tools:recovery.run.keepsFiles", { target: plan.target }), confirm: t("tools:recovery.run.forget") });
    if (yes) step(plan.id, "forget").then(() => openTool(repo, "recovery", { drive: plan.drive }), notifyFailure);
  };
  const isRunning = plan.state === "running";
  return (
    <div className="h-full overflow-auto" data-testid="recovery-run">
      <div className="mx-auto max-w-5xl space-y-3 pb-4">
        <ToolHead repo={repo} title={t(plan.is_trial ? "tools:recovery.run.titleTrial" : "tools:recovery.run.title", { drive: name })} mark={plan.is_trial && <Pill tone="accent">{t("tools:recovery.trial")}</Pill>}
          about={<>{plan.is_trial && <span translate="no" className="break-all">{pathOn(plan.top, plan.way)} · </span>}{t(plan.is_trial ? "tools:recovery.run.aboutTrial" : "tools:recovery.run.about", { when: format.moment(plan.at) })}</>}
          tools={<>
            <Button look="quiet" onClick={() => openTool(repo, "recovery", { drive: plan.drive })}>{t("tools:recovery.run.figures")}</Button>
            <Button data-testid="recovery-forget" disabled={isRunning} title={isRunning ? t("tools:recovery.run.stopFirst") : undefined} onClick={() => void forget()}>{t("tools:recovery.run.forget")}</Button>
            {plan.finished === null && <Button look={plan.checked ? "primary" : "normal"} data-testid="recovery-finish" disabled={isRunning} title={isRunning ? t("tools:recovery.run.stopFirst") : undefined} onClick={() => { step(plan.id, "finish").catch(notifyFailure); }}>{t("tools:recovery.run.finish")}</Button>}
            <Help docs="drive-recovery#after-a-drive-failed">{t("tools:recovery.help")}</Help>
          </>} />
        <Steps repo={repo} plan={plan} />
      </div>
    </div>
  );
}
