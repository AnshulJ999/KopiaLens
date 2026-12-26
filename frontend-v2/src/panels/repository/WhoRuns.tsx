import { useMutation, useQuery } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { pauseChoices, pauseRepo } from "@/actions/backups";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { appQuery } from "@/data/app";
import { appKey } from "@/data/areas";
import { queryClient } from "@/data/client";
import { engineQuery, resumeBackups } from "@/data/engine";
import { useWhyOff } from "@/data/permissions";
import * as format from "@/format/format";
import { showDocs } from "@/panels/help/openDocs";
import { startJob } from "@/panels/job/job";
import { say } from "@/text/text";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { HelpButton } from "@/ui/Help";
import { DropMenu } from "@/ui/menu/DropMenu";
import { notify, notifyFailure } from "@/ui/notice";
import { showTasks } from "@/panels/tasks/TasksWindow";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import { Callout, Facts, Field, Input, Note } from "@/ui/parts";

type State = Answer<"/api/engine/repo", "get">;
/** Before a repository was ever asked about, only the choice is known. */
type Status = Partial<Extract<State["status"], { state: string }>> & Pick<State["status"], "choice">;
export const whoRunsQuery = (repo: string) => ({ queryKey: appKey("engine-repo", repo), queryFn: ({ signal }: { signal: AbortSignal }) => api.get("/api/engine/repo", { query: { repo }, signal }), staleTime: 0, retry: false });

/** A command typed in a terminal finds its repository through this file. */
const isDefaultFile = (file: string | undefined): boolean => /[\\/]repository\.config$/.test(file ?? "");

/** The other app that would run them; null when none is known. */
function otherApp({ view }: State): string | null {
  const running = view.running.find((r) => r.app !== "kopialens");
  return running ? running.label : view.kopiaui_config ? "KopiaUI" : view.blinkdisk ? "BlinkDisk" : null;
}

const Option = ({ on, title, note, onChoose, name }: { on: boolean; title: string; note: ReactNode; onChoose: () => void; name: string }) => (
  <label aria-label={title} className={cn("flex cursor-pointer items-start gap-2 rounded-md border p-2.5", on ? "border-fg" : "border-bd")}>
    <input type="radio" name={name} checked={on} onChange={onChoose} className="mt-0.5" /><span><span className="font-medium">{title}</span><span className="block text-xs text-muted">{note}</span></span>
  </label>
);

/** This computer goes by two names in the repository, or by another one than its snapshots have. */
function Names({ repo, state }: { repo: string; state: State }) {
  const { t } = useTranslation("engine");
  const off = useWhyOff(repo, "non_destructive");
  const who = state.identity;
  if (!who) return null;
  const otherName = who.merge_from ?? "";
  const change = async () => {
    const agreed = await ask({
      title: t("names.connectTitle", { name: who.suggested }), facts: [[t("names.now"), who.current], [t("names.after"), who.suggested]],
      ...(who.kopiaui_shares_file && { callout: t("names.shared") }), note: t("names.connectNote"), confirm: t("names.change"),
    });
    if (!agreed) return;
    await api.post("/api/engine/identity", { repo, identity: who.suggested }).then(() => { notify(t("names.changed", { name: who.suggested })); void queryClient.invalidateQueries({ queryKey: appKey("engine-repo", repo) }); }, notifyFailure);
  };
  const merge = async (dry: boolean) => {
    const agreed = dry || await ask({
      title: t("names.mergeTitle", { from: otherName, to: who.suggested }), facts: [[t("names.from"), otherName], [t("names.into"), who.suggested], [t("names.afterwards"), t("names.oneHistory")]],
      callout: t("names.policies", { name: who.current }), note: t("names.dryFirst"), confirm: t("names.merge"), danger: true,
    });
    if (agreed) await startJob("move_history", repo, { src: who.merge_from, dst: who.suggested, dry }, `${otherName} → ${who.suggested}`);
  };
  return (
    <Callout className="space-y-1.5">
      {who.split && <p title={t("names.splitTip")}>{t("names.split", { one: who.suggested, two: otherName })}</p>}
      {who.connect_needed && <p title={t("names.currentTip", { current: who.current, suggested: who.suggested })}>{t("names.current", { name: who.current })}</p>}
      <div className="flex flex-wrap gap-2">
        {who.connect_needed && <Button className="h-6" disabled={!!off} title={off ?? undefined} onClick={() => void change()}>{t("names.connect", { name: who.suggested })}</Button>}
        {who.split && <><Button className="h-6" onClick={() => void merge(true)}>{t("names.dryRun")}</Button><Button className="h-6" disabled={!!off} title={off ?? undefined} onClick={() => void merge(false)}>{t("names.mergeInto", { name: who.suggested })}</Button></>}
      </div>
    </Callout>
  );
}

function WhoRuns({ repo, inSetup, onClose }: { repo: string; inSetup: boolean; onClose: () => void }) {
  const { t } = useTranslation(["engine", "backups", "connect", "common"]);
  const { data: name = "" } = useQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo)?.name });
  const { data: state, error, refetch, isFetching } = useQuery(whoRunsQuery(repo));
  const off = useWhyOff(repo, "non_destructive");
  const [chosen, setChosen] = useState<"kopialens" | "external" | null>(null);
  const [way, setWay] = useState<"move" | "share" | null>(null);
  const [password, setPassword] = useState("");
  const view = state?.view;
  const status = state?.status as Status | undefined;
  const other = state ? otherApp(state) : null;
  const choice = chosen ?? status?.choice;
  const how = !view?.kopiaui_shares_file ? "share" : way ?? (isDefaultFile(view.config) ? "share" : "move");
  const changes = !!status && choice !== status.choice;
  const takesOver = changes && choice === "kopialens";
  const ready = changes && (!takesOver || (how === "move" ? !!password : !view?.conflict));
  const known = ["kopiaui", "blinkdisk", "kopia", "kopialens", "none"] as const;
  const app = (id: string) => { const k = known.find((x) => x === id); return k ? t(`backups:app.${k}`) : id; };

  const save = useMutation({
    mutationFn: async () => {
      if (!view || !choice) return;
      const title = takesOver ? t("engine:take.title") : other ? t("engine:back.title", { app: other }) : t("engine:stop.title");
      const facts: [string, string][] = [[t("engine:repository"), name], ...(takesOver ? [
        [t("engine:schedules"), t("engine:take.schedules")], [t("engine:maintenance"), view.owner_is_us === false ? t("engine:take.stays", { owner: view.owner ?? "" }) : t("engine:take.runs")], ...(how === "move" ? [["KopiaUI", t("engine:take.kopiaui")]] : []),
      ] : [["KopiaLens", t("engine:stop.here")], [t("engine:then"), other ? t("engine:back.then", { app: other }) : t("engine:stop.then")]]) as [string, string][]];
      if (!await ask({ title, facts, ...(takesOver && { note: t("engine:take.note") }), confirm: takesOver ? t("engine:take.confirm") : t(other ? "engine:back.confirm" : "engine:stop.confirm") })) return;
      const answer = await api.post("/api/engine/choice", { repo, choice, how, password }) as { until_restart?: boolean } | undefined;
      notify(takesOver ? t(answer?.until_restart ? "engine:take.later" : "engine:take.done") : t(other ? "engine:back.done" : "engine:stop.done"));
      void queryClient.invalidateQueries({ queryKey: whoRunsQuery(repo).queryKey });
      setTimeout(() => void queryClient.invalidateQueries({ queryKey: engineQuery.queryKey }), 1500);
      onClose();
    },
  });
  const paused = !!status?.pause?.on;
  const reload = () => void refetch();
  const facts: [string, ReactNode][] = view && status ? [
    [t("engine:runsNow"), app(view.engine) + (!view.running.length && view.engine === "kopiaui" ? ` ${t("engine:whenOpen")}` : "")],
    ...(view.kopiaui_config ? [["KopiaUI", [t(view.kopiaui_running ? "engine:open" : "engine:notOpen"), ...(view.kopiaui_autostart ? [t("engine:atLogon")] : []), t(view.kopiaui_shares_file ? "engine:sameFile" : "engine:ownFile")].join(", ")] as [string, string]] : []),
    ...(view.blinkdisk ? [["BlinkDisk", t("engine:vault")] as [string, string]] : []), ...(view.identity ? [[t("engine:connectedAs"), view.identity] as [string, string]] : []),
    ...(view.owner ? [[t("engine:owner"), view.owner + (view.owner_is_us ? ` ${t("engine:thisConnection")}` : "")] as [string, string]] : []),
    ...(status.choice === "kopialens" && status.next ? [[t("engine:next"), format.time(status.next, true).shown] as [string, string]] : []),
    ...(paused ? [[t("engine:pausedLabel"), status.pause?.until ? t("engine:until", { when: format.moment(status.pause.until) }) : t("engine:untilResume")] as [string, string]] : []),
  ] : [];
  const problem = save.error?.message ?? error?.message;
  return (
    <Panel id="who-runs" size="medium" title={t("engine:title", { name })} beside={<HelpButton label={t("engine:help")} onClick={() => showDocs("backups", "who-runs-backups")} />} onClose={onClose}
      footer={{ start: status?.state === "failed" && <Note className="min-w-0 truncate text-danger">{status.error}</Note>, end: <Buttons onShowTasks={!inSetup && (() => showTasks(repo))} ready={ready && !off} why={off} busy={save.isPending} onSave={() => save.mutate()} /> }}>
      <div className="space-y-3 p-4">
        {!state && !error && <Note aria-live="polite">{t("engine:looking")}</Note>}
        {state && view && status && (
          <>
            <Facts rows={facts} />
            <Names repo={repo} state={state} />
            {(state.health ?? []).map((h) => <p key={h.title} className={cn("text-xs", h.level === "error" ? "text-danger" : "text-warn")}><span className="font-medium">{h.title}</span>{h.detail && <span className="text-muted"> · {h.detail}</span>}</p>)}
            {state.hints.map((h) => <p key={h.title} title={t("engine:hintTip")} className="text-xs text-muted">{h.title}{h.detail && ` · ${h.detail}`}</p>)}
            <div role="radiogroup" aria-label={t("engine:help")} className="space-y-2">
              <Option name="who" on={choice === "external"} title={other ?? t("engine:nobody")} note={t("engine:externalNote")} onChoose={() => setChosen("external")} />
              <Option name="who" on={choice === "kopialens"} title="KopiaLens" note={t("engine:kopialensNote")} onChoose={() => setChosen("kopialens")} />
            </div>
            {takesOver && (
              // Under the choice they belong to: what is asked only because of it.
              <form data-testid="engine-how" className="ml-4 space-y-2 border-l-2 border-bd pl-3" onSubmit={(e) => { e.preventDefault(); if (ready && !off) save.mutate(); }}>
                {view.kopiaui_shares_file && (
                  <div role="radiogroup" aria-label={t("engine:how")} className="space-y-2">
                    <Option name="how" on={how === "move"} title={t("engine:move.title")} note={<>{t("engine:move.note")}{isDefaultFile(view.config) && <span className="block text-warn">{t("engine:move.default")}</span>}</>} onChoose={() => setWay("move")} />
                    <Option name="how" on={how === "share"} title={t("engine:share.title")} note={t("engine:share.note")} onChoose={() => setWay("share")} />
                  </div>
                )}
                {how === "move" && <Field label={t("connect:password")}><Input type="password" value={password} data-testid="engine-password" onChange={(e) => setPassword(e.target.value)} /></Field>}
                {how === "move" && view.kopiaui_running && <Note>{t("engine:move.open")}</Note>}
                {view.conflict && how !== "move" && <Callout className="flex items-center gap-2"><span className="flex-1">{t("engine:quitFirst", { what: String(view.conflict) })}</span><Button className="h-6" disabled={isFetching} onClick={reload}>{t("engine:checkAgain")}</Button></Callout>}
                {view.blinkdisk && <Note>{t("engine:blinkdisk")}</Note>}
              </form>
            )}
            {status.choice === "kopialens" && (
              <div className="flex flex-wrap items-center gap-2 text-xs"><span className="text-muted">{t("engine:pause")}</span>
                {paused ? <Button onClick={() => void resumeBackups(repo).then(() => { notify(t("engine:resumed")); reload(); }, notifyFailure)}>{t("engine:resume")}</Button>
                  : <DropMenu entries={pauseChoices.map(({ id, label }) => ({ id, label: say(label), run: () => void pauseRepo(repo, id).then(reload) }))} button={<Button>{t("engine:pauseFor")}</Button>} />}
              </div>
            )}
          </>
        )}
        {problem && <p role="alert" className="text-xs break-words text-danger">{problem}</p>}
      </div>
    </Panel>
  );
}

function Buttons({ onShowTasks, ready, why, busy, onSave }: { onShowTasks: false | (() => void); ready: boolean; why: string | null; busy: boolean; onSave: () => void }) {
  const { t } = useTranslation(["engine", "common"]);
  return (
    <>
      {onShowTasks && <Button look="quiet" onClick={onShowTasks}>{t("engine:showTasks")}</Button>}
      <Button onClick={useClosePanel()}>{t("common:close")}</Button>
      <Button look="primary" data-testid="engine-save" disabled={!ready || busy} title={why ?? undefined} onClick={onSave}>{t(busy ? "engine:saving" : "engine:save")}</Button>
    </>
  );
}

/** Who runs a repository's backups: KopiaLens, or another app. */
export const showWhoRuns = (repo: string, inSetup = false): void => showPanel((close) => <WhoRuns repo={repo} inSetup={inSetup} onClose={close} />);
