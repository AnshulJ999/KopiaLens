import { Cloud, Globe, HardDrive, HardDrives, type Icon, Usb } from "@phosphor-icons/react";
import { useMutation, useQuery } from "@tanstack/react-query";
import { useId, useState } from "react";
import { Trans, useTranslation } from "react-i18next";
import { providersQuery } from "@/data/repoAdmin";
import * as format from "@/format/format";
import { separatorOf, withoutEnd } from "@/format/paths";
import { Added, NoFolderAttached } from "@/panels/repository/Connect";
import { Basics, ConnectForm, FolderInput, Identity, KeptIn, Name, Passwords, Seldom, type Start, useConnection } from "@/panels/repository/ConnectForm";
import { BackblazeMissing, FoundList, useFound } from "@/panels/repository/Found";
import { type Places, placesQuery, useSystem } from "@/screens/newbackup/facts";
import type { System } from "@/screens/newbackup/lists";
import { SameDrive } from "@/screens/newbackup/parts/Warnings";
import { driveOf } from "@/screens/newbackup/plan";
import { Button } from "@/ui/Button";
import { Help } from "@/ui/Help";
import { notifyFailure } from "@/ui/notice";
import { type Option, Options } from "@/ui/Options";
import { Pill, Section } from "@/ui/panel/parts";
import { Callout, Field, Note } from "@/ui/parts";
import { FindKopia, SampleButton } from "./ConnectParts";
import { Page, Problem, Space } from "./parts";
import { type About, dropRepo, goOn, goTo, keepRepo, useSetup } from "./state";

/** Folders of this computer, by where they lie. For kopia they are all the same kind of storage. */
type Spot = "drive" | "usb" | "nas" | "attached";
const SPOTS: Record<Spot, Icon> = { drive: HardDrive, usb: Usb, nas: HardDrives, attached: HardDrives };
/** The other kinds, the most usual first; one that isn't named here comes last. */
const REMOTE = ["b2", "s3", "gcs", "azure", "gdrive", "sftp", "webdav", "rclone"] as const;
const SERVERS: ReadonlySet<string> = new Set(["sftp", "webdav", "rclone"]);
const EXPLAINED = ["b2", "s3", "rclone"] as const;

/** The name of a folder on the user's disk, so it isn't translated. */
const FOLDER = "KopiaLens Backups";
const HINTS: Record<System, Record<Spot, string>> = {
  windows: { drive: `E:\\${FOLDER}`, usb: `F:\\${FOLDER}`, nas: "\\\\NAS\\Backups\\KopiaLens", attached: "/repository" },
  macos: { drive: `/Volumes/Backups/${FOLDER}`, usb: `/Volumes/USB/${FOLDER}`, nas: "/Volumes/nas/KopiaLens", attached: "/repository" },
  linux: { drive: "/mnt/backups/kopialens", usb: "/media/usb/kopialens", nas: "/mnt/nas/kopialens", attached: "/repository" },
};

const LINK = "tap text-fg underline underline-offset-2";

function Lead() {
  const { t } = useTranslation("setup");
  return <>{t("place.lead")} <Help className="inline-grid align-[-2px]">{t("place.repository")}</Help></>;
}

type Offer = Parameters<typeof useConnection>[0]["about"];

function Make({ about, offer, places }: { about: About; offer: Offer; places: Places | undefined }) {
  const { t } = useTranslation(["setup", "connect", "common"]);
  const added = useSetup((s) => s.added);
  const form = useId();
  const system = useSystem();
  const c = useConnection({ mode: "create", about: offer });
  const [chosen, setChosen] = useState<string | null>(null);
  const [typed, setTyped] = useState<Readonly<Record<string, string>>>({});
  /** An existing repository is connected instead: with what is known of it. */
  const [asking, setAsking] = useState<{ start?: Start } | null>(null);
  const kopiaMissing = !about.kopia.available;
  const found = useFound({ onAdded: keepRepo, onAsk: (start) => setAsking({ start }), setup: { newcomer: true, kopiaMissing } });

  const drives = places?.drives ?? [];
  // The drive the user's own files are on, which is a poor place for the backups of them.
  const home = places?.home ? driveOf(places.home, drives) : null;
  const [best] = home === null ? [] : drives.filter((d) => driveOf(d.path, drives) !== home).toSorted((a, b) => b.total - b.used - (a.total - a.used));
  const spots: readonly Spot[] = about.docker ? ["attached"] : ["drive", "usb", "nas"];
  const usual: Spot = about.docker ? "attached" : best ? "drive" : "usb";
  const at = chosen ?? usual;
  const spot = spots.find((s) => s === at);
  const suggested = spot === "drive" && best ? `${withoutEnd(best.path)}${separatorOf(best.path)}${FOLDER}` : "";
  const folder = typed[at] ?? suggested;
  const drive = spot ? driveOf(folder.trim(), drives) : null;
  const room = drives.find((d) => driveOf(d.path, drives) === drive);

  const make = useMutation({
    mutationFn: async () => {
      const repo = await c.send(spot ? { path: folder.trim() } : {}, t("setup:place.name"));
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
  const pick = (next: string) => { setChosen(next); c.choose(spots.some((s) => s === next) ? "filesystem" : next); make.reset(); };

  const kinds = c.offered.filter((p) => p.key !== "filesystem");
  const rank = (key: string) => { const i = REMOTE.findIndex((k) => k === key); return i < 0 ? REMOTE.length : i; };
  const explained = (key: string) => { const known = EXPLAINED.find((k) => k === key); return known && t(`setup:place.about.${known}`); };
  const near = spots.map((id): Option<string> => ({
    id, icon: SPOTS[id], name: t(`setup:place.spots.${id}.name`), about: t(`setup:place.spots.${id}.about`), mark: id === usual && !about.docker && <Pill tone="ok">{t("connect:recommended")}</Pill>,
  }));
  const far = kinds.toSorted((a, b) => rank(a.key) - rank(b.key)).map((p): Option<string> => ({ id: p.key, icon: SERVERS.has(p.key) ? Globe : Cloud, name: p.label, about: explained(p.key) }));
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
          <div className="@container space-y-2">
            <Options label={t("setup:place.label")} columns="three" value={spot ?? null} choices={near} onChoose={pick} />
            <h2 className="pt-1 text-xs font-medium">{t("setup:place.remote")}</h2>
            <Options label={t("setup:place.remote")} columns="three" className="phone:grid-cols-2" value={spot ? null : at} choices={far} onChoose={pick} />
          </div>
          <div className="@container space-y-2.5">
            {spot ? (
              <>
                <Field label={t("setup:place.folder")}><FolderInput value={folder} placeholder={HINTS[system][spot]} onChange={(path) => setTyped((all) => ({ ...all, [at]: path }))} /></Field>
                <Note>{room && drive && <span data-testid="place-free">{t("setup:place.free", { drive, size: format.size(room.total - room.used) })} </span>}{t("setup:place.made")}</Note>
                {home !== null && drive === home && <SameDrive drive={home} canChoose />}
                {about.docker && !found.container?.attached.length && <NoFolderAttached />}
              </>
            ) : <Basics c={c} />}
          </div>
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
