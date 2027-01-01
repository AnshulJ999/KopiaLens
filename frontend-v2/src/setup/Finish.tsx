import { ArrowRight } from "@phosphor-icons/react";
import { useMutation, useQueries } from "@tanstack/react-query";
import { type ReactNode, useEffect } from "react";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import type { Repo } from "@/data/app";
import { contentsQuery, sizeRange, timeRange, whereOf } from "@/data/repoAdmin";
import * as format from "@/format/format";
import { designNow } from "@/look/design";
import { showDocs } from "@/panels/help/openDocs";
import { showWhoRuns, whoRunsQuery } from "@/panels/repository/WhoRuns";
import { DayTime } from "@/panels/settings/controls";
import { START_LIST, type StartList } from "@/screens/overview/startList";
import { queryClient } from "@/data/client";
import { Button } from "@/ui/Button";
import { ask } from "@/ui/confirm/confirm";
import { HelpButton } from "@/ui/Help";
import { Check, Facts, Note } from "@/ui/parts";
import { keepLayout } from "@/ui/table/layouts";
import { Whole } from "@/ui/Whole";
import { leaveAfterSetup } from "./after";
import { Hint, Page, Problem, Space } from "./parts";
import { PasswordsToKeep } from "./Passwords";
import { change, endsWithPage, firstRepo, goOn, goTo, isMade, isOnly, kopiaOnes, type Step, stepsOf, useSetup } from "./state";

const set = useSetup.setState;

/** How long the first index will take, and how big it will be, over all repositories that get one. */
function useEstimate(): { time: string; size: string } | null {
  const added = useSetup((s) => s.added).filter((r) => r.kind !== "backblaze" && !r.sample && !r.via_server);
  const contents = useQueries({ queries: added.map((r) => contentsQuery(r.id)) });
  const all = contents.flatMap(({ data }) => (data?.snapshots && data.estimate ? [data.estimate] : []));
  if (!all.length) return null;
  const sum = (what: "seconds" | "bytes"): number[] => [0, 1].map((i) => all.reduce((n, e) => n + (e[what][i] ?? 0), 0));
  return { time: timeRange(sum("seconds")), size: sizeRange(sum("bytes")) };
}

/**
 * Who makes each repository's backups. One that was created in this setup has nothing else that would,
 * so KopiaLens takes it on, once: handing it back afterwards stays.
 */
const taken = new Set<string>();
export function useEngines(repos: readonly Repo[]): (repo: Repo) => string {
  const { t } = useTranslation(["setup", "backups", "engine"]);
  const states = useQueries({ queries: repos.map((r) => whoRunsQuery(r.id)) });
  useEffect(() => {
    repos.forEach((repo, i) => {
      const { view, status } = states[i]?.data ?? {};
      if (!isMade(repo) || taken.has(repo.id) || !view || !status) return;
      taken.add(repo.id);
      if (status.choice === "kopialens" || view.engine !== "none" || view.conflict) return;
      void api.post("/api/engine/choice", { repo: repo.id, choice: "kopialens", how: "share", password: "" }).catch(() => { /* the line below still says that nothing runs them */ })
        .then(() => queryClient.invalidateQueries({ queryKey: whoRunsQuery(repo.id).queryKey }));
    });
  }, [repos, states]);
  return (repo) => {
    const { data, error } = states[repos.findIndex((r) => r.id === repo.id)] ?? {};
    if (error) return t("setup:backups.unknown");
    if (!data) return t("setup:backups.checking");
    if (data.status.choice === "kopialens") return "KopiaLens";
    const { engine, running } = data.view;
    if (engine === "none") return t("setup:backups.nothing");
    const known = (["kopiaui", "blinkdisk", "kopia", "kopialens"] as const).find((x) => x === engine);
    return (known ? t(`backups:app.${known}`) : engine) + (engine === "kopiaui" && !running.length ? ` ${t("engine:whenOpen")}` : "");
  };
}

/** How the index is kept up to date once it is on, and whether that happens at a time of day. */
function updatesOf(chosen: "daily" | "changes" | "interval" | "off" | undefined): { mode: "daily" | "changes" | "interval"; byTime: boolean } {
  const mode = !chosen || chosen === "off" ? "daily" : chosen;
  return { mode, byTime: mode !== "interval" };
}

/** The first index: how long it takes, who runs the backups, and when it is brought up to date. */
export function Start() {
  const { t } = useTranslation(["setup", "settings", "connect", "common"]);
  const { added, auto, time, about } = useSetup();
  const kopia = kopiaOnes(added);
  const estimate = useEstimate();
  const engineOf = useEngines(kopia);
  const sample = isOnly(added, "sample");
  const { mode, byTime } = updatesOf(about?.index_mode);
  return (
    <Page title={t(sample ? "setup:start.sample" : "setup:start.title")} lead={t(sample ? "setup:start.sampleLead" : isOnly(added, "backblaze") ? "setup:start.backblaze" : "setup:start.lead")} gap="space-y-5" data-testid="setup-start"
      {...(!sample && { docs: ["indexing", "first-index", t("settings:sections.indexing")] as const })}
      footer={<><Button onClick={() => goTo("protect")}>{t("common:back")}</Button><Space /><Button look="primary" data-testid="setup-next" onClick={() => goOn("start")}>{t("setup:continue")}</Button></>}>
      {estimate && <Facts rows={[[t("setup:start.time"), <Hint key="time" tip={t("setup:start.timeTip")}><span className="inline-block first-letter:uppercase">{estimate.time}</span></Hint>], [t("setup:start.size"), <span key="size" className="inline-block first-letter:uppercase">{estimate.size}</span>]]} />}
      {!sample && <Note>{t("setup:start.keepUsing")}</Note>}
      {kopia.length > 0 && (
        <>
          <section className="space-y-1" data-testid="setup-backups">
            <h2 className="flex items-center gap-2 font-medium"><Hint tip={t("setup:backups.tip")}>{t("setup:backups.title")}</Hint><HelpButton label={t("setup:docs", { about: t("setup:backups.docs") })} onClick={() => showDocs("backups", "who-runs-backups")} /></h2>
            {kopia.map((r) => (
              <div key={r.id} className="flex items-center gap-2 text-xs">
                <span className="min-w-0 truncate" translate="no">{r.name}</span><span className="shrink-0 text-muted">{engineOf(r) === t("setup:backups.checking") || engineOf(r) === t("setup:backups.unknown") ? engineOf(r) : t("setup:backups.by", { app: engineOf(r) })}</span>
                <Button look="quiet" className="ml-auto h-5.5" onClick={() => showWhoRuns(r.id, true)}>{t("setup:changeMore")}</Button>
              </div>
            ))}
            <Note>{t("setup:backups.note")}</Note>
          </section>
          <section className="space-y-1.5">
            <h2 className="font-medium">{t("setup:updates.title")}</h2>
            <Check checked={auto} data-testid="setup-auto" onChange={(e) => set({ auto: e.target.checked })}>{t(`setup:updates.${mode}`)}</Check>
            {byTime && <DayTime named value={time} disabled={!auto} label={t("setup:updates.time")} onSave={(next) => set({ time: next })} />}
            <Note>{t("setup:updates.note")}</Note>
          </section>
        </>
      )}
    </Page>
  );
}

/** Everything that was chosen, before anything starts. `first`: the first backup, for someone new. */
export function Summary({ first }: { first?: { rows: readonly (readonly [name: string, value: string])[]; isReady: boolean; start: () => Promise<void>; warnings: ReactNode } }) {
  const { t } = useTranslation(["setup", "account", "common"]);
  const { about, added, protection, hasEncrypted, form, remembered, auto, time, usedKopia } = useSetup();
  const kopia = kopiaOnes(added);
  const engineOf = useEngines(kopia);
  const estimate = useEstimate();
  const sample = isOnly(added, "sample");
  const { mode, byTime } = updatesOf(about?.index_mode);
  // A repository made just now holds nothing to index yet; what else was added does.
  const fresh = firstRepo({ about, usedKopia, added });
  const isEmpty = fresh !== null;
  const wanted = added.filter((r) => !r.sample && !(isEmpty && isMade(r))).map((r) => r.id);
  const toPage = endsWithPage({ about, usedKopia, added });
  const finish = useMutation({
    mutationFn: async (index: boolean) => {
      // First, so that setup stays open where it can't be started.
      if (first) await first.start();
      // The nightly update was only asked about where kopia has something to index.
      const settings = kopia.length ? { index_mode: auto ? mode : "off", ...(auto && byTime && { index_time: time }) } : {};
      // Whoever makes their first repository here hasn't used kopia before
      const isNewcomer = !about?.rerun && kopia.length > 0 && kopia.every(isMade);
      await api.post("/api/settings", { kopialens: { ...settings, ...(isNewcomer && { sources_view: "simple" }) }, last_repo: (fresh ?? added[0])?.id ?? "" });
      if (fresh) await keepLayout<StartList>(START_LIST, { version: 1, repo: fresh.id });
      await api.post("/api/onboarding/finish");
      if (index && wanted.length) await api.post("/api/onboarding/start-indexing", { repos: wanted });
      const isTourOff = isEmpty && designNow<"both" | "list" | "tour">("suend", "both") === "list";
      if (!about?.rerun && (toPage || !isTourOff)) leaveAfterSetup(toPage ? "new-backup" : "tour");
      location.reload();
    },
  });
  const nextRun = (): string => {
    if (!byTime) return t("setup:skipIndex.within");
    const [hours = 0, minutes = 0] = time.split(":").map(Number);
    const at = new Date();
    at.setHours(hours, minutes, 0, 0);
    return t(at > new Date() ? "setup:skipIndex.today" : "setup:skipIndex.tomorrow", { time: format.timeOfDay(time) });
  };
  const skip = async () => {
    if (await ask({ title: t("setup:skipIndex.title"), body: t("setup:skipIndex.body"), note: auto ? t("setup:skipIndex.starts", { when: nextRun() }) : t("setup:skipIndex.never"), confirm: t("setup:skipIndex.confirm") })) finish.mutate(false);
  };
  if (!about) return null;
  const was = about.encryption_level;
  const kept = !form.remember ? "" : t(remembered === "waiting" ? "setup:summary.waiting" : remembered === "unavailable" ? "setup:summary.refused" : "setup:summary.itself");
  const unchanged = t(about.rerun ? "setup:unchanged" : "setup:off");
  const encryption = hasEncrypted ? [t(`account:levels.${form.level}.name`), kept].filter(Boolean).join(", ") : was !== "off" ? t(`account:levels.${was}.name`) : protection === "account" && form.level === "off" ? t("setup:off") : unchanged;
  // An account that exists changes in Settings, where the password is asked for.
  const protect = protection === "account" ? null : "protect" as const;
  const rows: [name: string, value: string, step: Step | "above" | null][] = [
    [t(first ? "setup:first.goTo" : "setup:summary.repositories"), (first && fresh ? `${fresh.name} (${whereOf(fresh.storage?.type ?? "", fresh.storage?.config)})` : added.map((r) => (r.via_server ? t("setup:summary.browseOnly", { name: r.name }) : r.name)).join(", ")) || t("account:none"), "connect"],
    ...(first && added.length > 1 ? [[t("setup:summary.also"), added.filter((r) => r !== fresh).map((r) => r.name).join(", "), "connect"] as [string, string, Step]] : []),
    // They are all on one page, so one button leads there.
    ...(first ? first.rows.map(([name, value], i) => [name, value, i ? "above" : "start"] as [string, string, Step | "above"]) : []),
    [t("account:signIn"), protection === "account" ? t("setup:on") : protection === "skipped" ? t("setup:off") : unchanged, protect], [t("account:encryption"), encryption, protect],

    ...(kopia.length ? [
      [t(isEmpty ? "setup:summary.madeBy" : "setup:backups.title"), kopia.map((r) => (isEmpty && kopia.length === 1 ? engineOf(r) : `${r.name}: ${engineOf(r)}`)).join(", "), isEmpty ? null : "start"] as [string, string, Step | null],
      [t("setup:summary.updates"), auto ? t(`setup:summary.${mode}`, { time: format.timeOfDay(time) }) : t("setup:off"), isEmpty ? null : "start"] as [string, string, Step | null],
    ] : []),
  ];
  const starts: [page: string, name: string][] = [
    usedKopia === "no" && !about.rerun && kopia.length && !first && !toPage ? ["guide-start-from-scratch", t("setup:next.first")] : ["dashboard", t("setup:next.dashboard")],
    ["guide-find-space", t("setup:next.space")], ["getting-started", t("setup:next.read")],
  ];
  const busy = finish.isPending;
  return (
    <Page title={t("setup:summary.title")} lead={t("setup:summary.lead")} data-testid="setup-summary"
      footer={<><Button disabled={busy} onClick={() => goTo(stepsOf(about).at(-2) ?? "connect")}>{t("common:back")}</Button><Space />
        {!sample && !isEmpty && <Button look="quiet" disabled={busy} data-testid="setup-skip-index" onClick={() => void skip()}>{t("setup:skipIndex.confirm")}</Button>}
        <Button look="primary" disabled={busy || first?.isReady === false} data-testid="setup-finish" onClick={() => finish.mutate(!sample)}>{t(first ? busy ? "setup:starting" : "setup:first.start" : toPage ? "setup:next.first" : sample || isEmpty ? busy ? "setup:opening" : "setup:open" : busy ? "setup:starting" : "setup:startIndexing")}</Button></>}>
      <Facts rows={[
        ...rows.map(([name, value, step]) => [name, (
          <span key={name} className="flex min-w-0 items-center gap-2"><Whole className="flex-1">{value}</Whole>
            {step === "above" ? null : step ? <Button className="h-5.5" disabled={busy} data-testid={`setup-change-${step}`} onClick={() => change(step)}>{t("setup:change")}</Button> : <Note className="shrink-0">{t("setup:inSettings")}</Note>}</span>
        )] as const),
        ...(estimate ? [[t("setup:summary.time"), <span key="time" className="inline-block first-letter:uppercase">{estimate.time}</span>] as const] : []),
      ]} />
      {first?.warnings}
      {fresh && <PasswordsToKeep repo={fresh} />}
      <div>
        <h2 className="mb-1 font-medium">{t("setup:next.title")}</h2>
        <ul className="space-y-1">{starts.map(([page, name]) => <li key={page} className="flex items-center gap-2"><ArrowRight size={14} className="shrink-0 text-muted" /><button type="button" className="tap text-left underline underline-offset-2" onClick={() => showDocs(page)}>{name}</button></li>)}</ul>
      </div>
      <Problem of={finish.error} />
    </Page>
  );
}
