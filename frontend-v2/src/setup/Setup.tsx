import { Check as Tick, X } from "@phosphor-icons/react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { onApiEvent } from "@/api/events";
import { type Repo, setupQuery } from "@/data/app";
import { freshnessQuery } from "@/data/freshness";
import { queryClient } from "@/data/client";
import { showDocs } from "@/panels/help/openDocs";
import { showReport } from "@/panels/help/Report";
import { foundBackblazeQuery } from "@/data/repoAdmin";
import { Connect, removeAdded } from "@/panels/repository/Connect";
import { useSample } from "@/panels/repository/useSample";
import { useChoices } from "@/screens/newbackup/choices";
import { Logo } from "@/shell/Logo";
import { Button, IconButton } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { ConfirmHost } from "@/ui/confirm/ConfirmHost";
import { notifyFailure } from "@/ui/notice";
import { PanelHost } from "@/ui/panel/open";
import { Bar, Callout, Field, Input, Note } from "@/ui/parts";
import { Start, Summary } from "./Finish";
import { FirstBackup, FirstSummary } from "./FirstBackup";
import { Answer, Page, Problem, Space } from "./parts";
import { Protect, SaveKey } from "./Protect";
import { type About, beginSetup, closeSetup, firstRepo, goOn, goTo, kopiaOnes, numberOf, saveHosts, type Step, type STEPS, stepsOf, useSetup } from "./state";

const set = useSetup.setState;

/** A server install closes setup half an hour after it started; the code from its log opens it again. */
function EnterCode() {
  const { t } = useTranslation(["setup", "account"]);
  const [code, setCode] = useState("");
  const go = useMutation({ mutationFn: () => api.post("/api/onboarding/setup-code", { code: code.trim() }), onSuccess: () => location.reload() });
  return (
    <form onSubmit={(e) => { e.preventDefault(); if (code.trim()) go.mutate(); }}>
      <Page title={t("setup:code.title")} lead={t("setup:code.lead")} gap="space-y-3" data-testid="setup-code"
        footer={<><Space /><Button type="submit" look="primary" disabled={!code.trim() || go.isPending}>{t(go.isPending ? "setup:code.busy" : "setup:continue")}</Button></>}>
        <Field label={t("account:code")} className="max-w-xs"><Input value={code} placeholder="XXXX-XXXX" spellCheck={false} ref={(box) => box?.focus()} onChange={(e) => setCode(e.target.value)} className="font-mono" /></Field>
        <Note><Trans t={t} i18nKey="setup:code.docker" components={{ code: <code translate="no" /> }} /></Note>
        <Problem of={go.error} />
      </Page>
    </form>
  );
}

function Welcome({ onSkip }: { onSkip: () => void }) {
  const { t } = useTranslation("setup");
  const used = useSetup((s) => s.usedKopia);
  const { data: backblaze } = useQuery(foundBackblazeQuery);
  const go = useMutation({ mutationFn: () => api.post("/api/onboarding/answer", { kopia_user: used === "yes" ? "yes" : "no" }), onSuccess: () => goOn("welcome") });
  return (
    <Page title={t("welcome.title")} lead={t("welcome.lead")} data-testid="setup-welcome"
      footer={<><Button look="quiet" disabled={go.isPending} data-testid="setup-skip" onClick={onSkip}>{t("skip.now")}</Button><Space /><Button look="primary" disabled={go.isPending} data-testid="setup-next" onClick={() => go.mutate()}>{t("welcome.go")}</Button></>}>
      <ul className="space-y-1">{(["beside", "nothing"] as const).map((x) => <li key={x} className="flex gap-2"><Tick size={16} className="mt-0.5 shrink-0 text-ok" />{t(`welcome.${x}`)}</li>)}</ul>
      <fieldset className="space-y-2 rounded-md border border-bd p-3">
        <legend className="px-1 font-medium">{t("welcome.used")}</legend>
        {(["yes", "no", "backblaze"] as const).map((x) => <Answer key={x} name="used" on={used === x} title={t(`welcome.${x}`)} note={t(`welcome.${x}Note`)} onChoose={() => set({ usedKopia: x })}
          mark={x === "backblaze" && backblaze?.found && <span className="ml-2"><span className="kl-pill kl-ok">{t("welcome.found")}</span></span>} />)}
      </fieldset>
      <div>
        <h2 className="mb-1 font-medium">{t("welcome.next")}</h2>
        <ol className="list-decimal space-y-0.5 pl-5"><li>{t(used === "backblaze" ? "welcome.backblazeStep" : used === "no" ? "welcome.place" : "welcome.connect")}</li><li>{t("welcome.protect")} <span className="text-xs text-muted">({t("optional")})</span></li><li>{t(used === "no" ? "welcome.first" : "welcome.index")}</li><li>{t("welcome.summary")}</li></ol>
      </div>
      <Problem of={go.error} />
    </Page>
  );
}

/** kopia itself wasn't found on this computer. */
function FindKopia({ about }: { about: About }) {
  const { t } = useTranslation(["setup", "repos"]);
  const [path, setPath] = useState("");
  const use = useMutation({ mutationFn: () => api.post("/api/setup/kopia", { path: path.trim() }), onSuccess: (kopia) => set({ about: { ...about, kopia } }) });
  return (
    <form className="space-y-2" onSubmit={(e) => { e.preventDefault(); if (path.trim()) use.mutate(); }}>
      <Callout>{t("setup:kopia.missing")}</Callout>
      <div className="flex flex-wrap items-end gap-2">
        <Field label={t("repos:kopia.path")} className="min-w-56 flex-1"><Input value={path} spellCheck={false} onChange={(e) => setPath(e.target.value)} /></Field>
        <Button type="submit" className="h-[2.125rem]" disabled={!path.trim() || use.isPending}>{t("setup:kopia.use")}</Button>
      </div>
      <Problem of={use.error} />
    </form>
  );
}

function ConnectStep({ about }: { about: About }) {
  const { t } = useTranslation(["setup", "common"]);
  const { added, usedKopia } = useSetup();
  const newcomer = usedKopia === "no" && !about.rerun;
  const onlyBackblaze = usedKopia === "backblaze" && !about.rerun;
  const kopiaMissing = !about.kopia.available && !onlyBackblaze;
  const sample = added.find((r) => r.sample);
  const add = (repo: Repo) => set((s) => ({ added: [...s.added.filter((r) => r.id !== repo.id), repo] }));
  const drop = (repo: Repo) => set((s) => ({ added: s.added.filter((r) => r.id !== repo.id) }));
  const { add: make, step } = useSample(add);
  const ready = added.length > 0 && (!kopiaMissing || added.every((r) => r.sample || r.kind === "backblaze"));
  return (
    <Page title={t(onlyBackblaze ? "setup:connect.backblazeTitle" : newcomer ? "setup:connect.newcomerTitle" : "setup:connect.title")} docs={["getting-started", "1-connect-your-repositories", t("setup:connect.about")]}
      lead={t(onlyBackblaze ? "setup:connect.backblaze" : newcomer ? "setup:connect.newcomer" : "setup:connect.lead")} data-testid="setup-connect"
      footer={<>
        <Button look="quiet" title={t("setup:sample.tip")} disabled={make.isPending || !!sample} data-testid="setup-sample" onClick={() => make.mutate()}>{t(make.isPending ? "setup:sample.busy" : sample ? "setup:sample.done" : "setup:sample.try")}</Button>
        {make.isPending && <span className="flex items-center gap-2 text-xs text-muted"><span className="w-24"><Bar value={null} label={step} /></span>{step}</span>}
        <Space />{!about.rerun && <Button onClick={() => goTo("welcome")}>{t("common:back")}</Button>}
        <Button look="primary" disabled={!ready} data-testid="setup-next" onClick={() => goOn("connect")}>{t("setup:continue")}</Button>
      </>}>
      {kopiaMissing && <FindKopia about={about} />}
      {sample && added.length > 1 && (
        <Callout className="flex flex-wrap items-center gap-2" data-testid="setup-sample-offer"><span className="min-w-0 flex-1">{t("setup:sample.still")}</span><Button onClick={() => void removeAdded(sample).then((gone) => { if (gone) drop(sample); })}>{t("setup:sample.remove")}</Button></Callout>
      )}
      <Connect added={added} onAdded={add} onRemoved={drop} setup={{ newcomer, kopiaMissing, onlyBackblaze }} />
      {onlyBackblaze && <Note>{t("setup:connect.more")} <button type="button" className="tap text-fg underline underline-offset-2" data-testid="setup-kopia-too" onClick={() => set({ usedKopia: "yes" })}>{t("setup:connect.kopiaToo")}</button></Note>}
    </Page>
  );
}

/** Where setup is. A step that is done can be opened again. */
function Steps({ about, step }: { about: About; step: Step }) {
  const { t } = useTranslation("setup");
  const now = numberOf(about, step);
  const first = useSetup((s) => firstRepo(s) !== null || s.usedKopia === "no");
  const nameOf = (s: (typeof STEPS)[number]) => t(s === "start" && first && !about.rerun ? "steps.first" : `steps.${s}`);
  return (
    <ol aria-label={t("steps.label")} className="flex flex-wrap items-center gap-1 text-xs">
      {stepsOf(about).map((s, i) => {
        const done = i < now;
        return (
          <li key={s} className="flex items-center gap-1">
            {i > 0 && <span className={cn("border-t border-bd phone:w-2", first && !about.rerun ? "w-2" : "w-5")} />}
            <button type="button" disabled={!done} aria-current={i === now ? "step" : undefined} aria-label={nameOf(s)} onClick={() => goTo(s)}
              className={cn("flex items-center gap-1.5 rounded-full px-2 py-1 disabled:cursor-default phone:px-1", i === now ? "bg-sel font-medium" : done ? "hover:bg-hover" : "text-muted")}>
              <span className={cn("grid size-4 place-items-center rounded-full border text-[0.625rem]", done ? "border-ok-bd text-ok" : "border-bd")}>{done ? <Tick size={10} weight="bold" /> : i + 1}</span>
              <span className={cn(i !== now && "phone:hidden")}>{nameOf(s)}</span>{s === "protect" && <span className="text-(length:--fs-xs) font-normal text-muted phone:hidden">{t("optional")}</span>}
            </button>
          </li>
        );
      })}
    </ol>
  );
}

/** Leaves setup for later. The app opens, with the way back in a banner. */
async function skipSetup(t: ReturnType<typeof useTranslation<["setup", "account"]>>["t"]): Promise<void> {
  const { about, step, added, protection } = useSetup.getState();
  if (!about) return;
  const welcome = step === "welcome";
  const ids = kopiaOnes(added).map((r) => r.id);
  const indexes = ids.length ? (await queryClient.fetchQuery({ ...freshnessQuery, staleTime: 0 })).repos.filter((f) => ids.includes(f.repo)) : [];
  const index = indexes.some((f) => f.running) ? "building" : indexes.some((f) => f.last_index) ? "built" : "none";
  const open = about.profile === "server" && protection !== "account";
  const agreed = await ask({
    title: t(welcome ? "setup:skip.title" : "setup:skip.laterTitle"), ...(open && { callout: t(about.ingress ? "setup:openHome" : "setup:openToAll") }),
    facts: [[t("setup:summary.repositories"), added.map((r) => r.name).join(", ") || t("setup:skip.noRepos")], [t("account:signIn"), t(protection === "account" ? "setup:on" : "setup:off")], [t("setup:steps.start"), t(`setup:skip.index.${index}`)]],
    note: t("setup:skip.note"), confirm: t(welcome ? "setup:skip.now" : "setup:skip.later"), danger: open && !about.ingress,
  });
  if (!agreed) return;
  await saveHosts();
  await api.post("/api/onboarding/skip", { step: welcome ? "" : step === "key" ? "start" : step, code: "" });
  location.reload();
}

/** Shown instead of the app until it is finished or left for later. Everything it sets can be changed in Settings. */
export default function Setup() {
  const { t } = useTranslation(["setup", "account"]);
  const { data } = useQuery(setupQuery);
  const { about, step, usedKopia, added, firstLater } = useSetup();
  const first = firstRepo({ about, usedKopia, added });
  const hasFolders = useChoices((c) => c.folders.length > 0);
  const [closed, setClosed] = useState(false);
  useEffect(() => { if (data?.setup_unlocked) beginSetup(data); }, [data]);
  // The time for setup can run out while it is open.
  useEffect(() => onApiEvent((event) => { if (event.type === "setup-code") setClosed(true); }), []);
  const needsCode = closed || data?.setup_unlocked === false;
  const later = () => void skipSetup(t).catch(notifyFailure);
  const link = "tap text-fg underline underline-offset-2";
  return (
    <div className="h-full overflow-y-auto text-sm">
      <div className="mx-auto max-w-3xl space-y-5 px-4 py-12 phone:py-4">
        <header className="flex flex-wrap items-center justify-between gap-3">
          <Logo />
          {about && !needsCode && <div className="flex items-center gap-2"><Steps about={about} step={step} />{about.rerun && <IconButton icon={X} label={t("setup:close")} look="normal" data-testid="setup-close" onClick={() => void closeSetup().catch(notifyFailure)} />}</div>}
        </header>
        <main className="rounded-lg border border-bd bg-surface shadow-sm">
          {needsCode ? <EnterCode /> : about && (
            <div key={step} className="kl-arrive">
              {step === "welcome" && <Welcome onSkip={later} />}
              {step === "connect" && <ConnectStep about={about} />}
              {step === "protect" && <Protect />}
              {step === "key" && <SaveKey />}
              {step === "start" && (first ? <FirstBackup repo={first} /> : <Start />)}
              {step === "summary" && (first && hasFolders && !firstLater ? <FirstSummary repo={first} /> : <Summary />)}
            </div>
          )}
        </main>
        {about && !needsCode && (
          <footer className="flex flex-wrap items-center justify-between gap-3 text-xs text-muted">
            {step === "welcome" && <span>{t("setup:help.need")} <button type="button" className={link} onClick={() => showDocs("getting-started")}>{t("setup:help.started")}</button></span>}
            <span>{t("setup:help.trouble")} <button type="button" className={link} data-testid="setup-report" onClick={showReport}>{t("setup:help.report")}</button></span>
            {step !== "welcome" && step !== "key" && !about.rerun && <button type="button" className={link} data-testid="setup-later" onClick={later}>{t("setup:skip.laterLink")}</button>}
          </footer>
        )}
      </div>
      <PanelHost />
      <ConfirmHost />
    </div>
  );
}
