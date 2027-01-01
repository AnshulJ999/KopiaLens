import { useMutation, useQuery } from "@tanstack/react-query";
import { useId, useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import { providersQuery } from "@/data/repoAdmin";
import { NoFolderAttached } from "@/panels/repository/attached";
import { Added } from "@/panels/repository/Connect";
import { ConnectForm } from "@/panels/repository/ConnectForm";
import { Identity, KeptIn, Name, type Offer, Passwords, Seldom, type Start, useConnection } from "@/panels/repository/fields";
import { BackblazeMissing, FoundList, useFound } from "@/panels/repository/Found";
import { NewPlaceFields, useNewPlace } from "@/panels/repository/Kinds";
import { type Places, placesQuery } from "@/screens/newbackup/facts";
import { Button } from "@/ui/Button";
import { Help } from "@/ui/Help";
import { notifyFailure } from "@/ui/notice";
import { Section } from "@/ui/panel/parts";
import { Callout, Note } from "@/ui/parts";
import { FindKopia, SampleButton } from "./ConnectParts";
import { Page, Problem, Space } from "./parts";
import { type About, dropRepo, goOn, goTo, keepRepo, useSetup } from "./state";

const LINK = "tap text-fg underline underline-offset-2";

function Lead() {
  const { t } = useTranslation("setup");
  return <>{t("place.lead")} <Help className="inline-grid align-[-2px]">{t("place.repository")}</Help></>;
}

function Make({ about, offer, places }: { about: About; offer: Offer; places: Places | undefined }) {
  const { t } = useTranslation(["setup", "connect", "common"]);
  const added = useSetup((s) => s.added);
  const form = useId();
  const c = useConnection({ mode: "create", about: offer });
  /** An existing repository is connected instead: with what is known of it. */
  const [asking, setAsking] = useState<{ start?: Start } | null>(null);
  const kopiaMissing = !about.kopia.available;
  const found = useFound({ onAdded: keepRepo, onAsk: (start) => setAsking({ start }), setup: { newcomer: true, kopiaMissing } });

  const place = useNewPlace(c, places, about.docker);

  const make = useMutation({
    mutationFn: async () => {
      const repo = await c.send(place.given(), t("setup:place.name"));
      if (!repo) return;
      // What is ticked comes along, so nobody ends without it. The page changes once the new one is known.
      const { asks, problem } = await found.addTicked().then((still) => ({ asks: still, problem: null }), (e: Error) => ({ asks: true, problem: e }));
      keepRepo(repo);
      if (problem) notifyFailure(problem);
      if (!asks) goOn("connect");
    },
  });
  const use = useMutation({ mutationFn: async (goes: boolean) => { const asks = await found.addTicked(); if (goes && !asks) goOn("connect"); } });
  const busy = make.isPending || use.isPending;
  const isMaking = !kopiaMissing && asking === null;
  const goesWithout = (found.wantsBackblaze || added.length > 0) && !found.picked.length;

  return (
    <Page title={t("setup:place.title")} lead={<Lead />} docs={["getting-started", "1-connect-your-repositories", t("setup:connect.about")]} data-testid="setup-place"
      footer={<>
        <SampleButton /><Space />
        <Button disabled={busy} className="phone:order-first" onClick={() => goTo("welcome")}>{t("common:back")}</Button>
        {goesWithout && <Button look="quiet" disabled={busy} data-testid="setup-without" onClick={() => use.mutate(true)}>{t("setup:place.without")}</Button>}
        {isMaking && <Button type="submit" form={form} look="primary" disabled={busy} data-testid="setup-next">{t(make.isPending ? "connect:create.busy" : "setup:place.go")}</Button>}
      </>}>
      {kopiaMissing && <FindKopia about={about} />}
      {isMaking && (
        <form id={form} className="space-y-4" data-testid="place-form" onSubmit={(e) => { e.preventDefault(); if (!busy) make.mutate(); }}>
          <NewPlaceFields place={place} onPick={() => make.reset()}>{about.docker && !found.container?.attached.length && <NoFolderAttached />}</NewPlaceFields>
          <div className="@container"><Passwords c={c}><Callout><Trans t={t} i18nKey="setup:place.password" components={{ b: <b className="font-semibold" /> }} /></Callout></Passwords></div>
          <details className="@container text-xs">
            <summary className="cursor-pointer text-muted select-none">{t("connect:advanced.title")}</summary>
            <div className="mt-2 space-y-3"><Name c={c} /><Identity c={c} /><KeptIn c={c} /><Seldom c={c} /></div>
          </details>
          <Problem of={make.error} />
        </form>
      )}
      {asking && <ConnectForm mode="existing" start={asking.start} onCancel={() => setAsking(null)} onAdded={(repo) => { setAsking(null); keepRepo(repo); }} />}
      {added.map((repo) => <Added key={repo.id} repo={repo} onRemoved={() => dropRepo(repo)} />)}
      {found.hasAny && (
        <Section title={t("setup:place.already")} data-testid="place-found">
          <FoundList found={found} />
          {isMaking && found.count > 0 && <Note>{t("setup:place.ticked")}</Note>}
          {found.picked.length > 0 && <div><Button disabled={busy} data-testid="connect-use" onClick={() => use.mutate(false)}>{t(use.isPending ? "connect:existing.busy" : "connect:found.use", { count: found.count })}</Button></div>}
          {use.error && <p role="alert" className="text-xs break-words whitespace-pre-line text-danger">{use.error.message}</p>}
        </Section>
      )}
      {!kopiaMissing && !asking && <p className="text-xs text-muted">{t(found.hasAny ? "setup:place.haveOther" : "setup:place.have")} <button type="button" className={LINK} data-testid="connect-existing" onClick={() => setAsking({})}>{t("setup:place.connect")}</button></p>}
      <BackblazeMissing />
    </Page>
  );
}

/**
 * Where someone new to backups keeps them: every kind of place at once, the one that suits most people
 * chosen already. What is on this computer stands below it.
 */
export function Place({ about }: { about: About }) {
  const { t } = useTranslation(["setup", "common"]);
  const { data, error } = useQuery(providersQuery);
  // Without the drives nothing can be suggested, but a folder can still be typed.
  // A drive that is plugged in meanwhile is seen when the user comes back.
  const { data: places, isPending } = useQuery({ ...placesQuery(""), staleTime: 0, refetchOnWindowFocus: true });
  if (data && !isPending) return <Make about={about} offer={data} places={places} />;
  return <Page title={t("setup:place.title")} lead={<Lead />} footer={<><Space /><Button onClick={() => goTo("welcome")}>{t("common:back")}</Button></>}><Problem of={error} /></Page>;
}
