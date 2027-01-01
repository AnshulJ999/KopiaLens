import { Cloud, Globe, HardDrive, HardDrives, type Icon, Usb } from "@phosphor-icons/react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { appQuery } from "@/data/app";
import { whereOf } from "@/data/repoAdmin";
import * as format from "@/format/format";
import { separatorOf, withoutEnd } from "@/format/paths";
import { type Places, useSystem } from "@/screens/newbackup/facts";
import type { System } from "@/screens/newbackup/lists";
import { SameDrive } from "@/screens/newbackup/parts/Warnings";
import { driveOf } from "@/screens/newbackup/plan";
import { type Option, Options } from "@/ui/Options";
import { Pill } from "@/ui/panel/parts";
import { Field, Note } from "@/ui/parts";
import { Basics, type Connection, FolderInput } from "./fields";

/** Folders of this computer, by where they lie. For kopia they are all the same kind of storage. */
type Spot = "drive" | "usb" | "nas" | "attached";
const SPOTS: Record<Spot, Icon> = { drive: HardDrive, usb: Usb, nas: HardDrives, attached: HardDrives };
/** The other kinds, the most usual first; one that isn't named here comes last. */
const REMOTE = ["b2", "s3", "gcs", "azure", "gdrive", "sftp", "webdav", "rclone", "server"] as const;
const SERVERS: ReadonlySet<string> = new Set(["sftp", "webdav", "rclone", "server"]);
const EXPLAINED = ["b2", "s3", "rclone", "server"] as const;

/** The name of a folder on the user's disk, so it isn't translated. */
const FOLDER = "KopiaLens Backups";
const HINTS: Record<System, Record<Spot, string>> = {
  windows: { drive: `E:\\${FOLDER}`, usb: `F:\\${FOLDER}`, nas: "\\\\NAS\\Backups\\KopiaLens", attached: "/repository" },
  macos: { drive: `/Volumes/Backups/${FOLDER}`, usb: `/Volumes/USB/${FOLDER}`, nas: "/Volumes/nas/KopiaLens", attached: "/repository" },
  linux: { drive: "/mnt/backups/kopialens", usb: "/media/usb/kopialens", nas: "/mnt/nas/kopialens", attached: "/repository" },
};

/** The kinds of storage that aren't a folder, as cards. */
function useFar(c: Connection): Option<string>[] {
  const { t } = useTranslation("setup");
  const rank = (key: string) => { const i = REMOTE.findIndex((k) => k === key); return i < 0 ? REMOTE.length : i; };
  const explained = (key: string) => { const known = EXPLAINED.find((k) => k === key); return known && t(`place.about.${known}`); };
  return c.offered.filter((p) => p.key !== "filesystem").toSorted((a, b) => rank(a.key) - rank(b.key)).map((p) => ({ id: p.key, icon: SERVERS.has(p.key) ? Globe : Cloud, name: p.label, about: explained(p.key) }));
}

/** Where a new repository goes: which card is taken, and the folder where it is one. */
export function useNewPlace(c: Connection, places: Places | undefined, isDocker: boolean) {
  const [chosen, setChosen] = useState<string | null>(null);
  const [typed, setTyped] = useState<Readonly<Record<string, string>>>({});
  const { data: used = [] } = useQuery({ ...appQuery, select: (s) => s.repos.map((r) => whereOf(r.storage?.type ?? "", r.storage?.config).toLowerCase()) });
  const drives = places?.drives ?? [];
  // The drive the user's own files are on, which is a poor place for the backups of them.
  const home = places?.home ? driveOf(places.home, drives) : null;
  const [best] = home === null ? [] : drives.filter((d) => driveOf(d.path, drives) !== home).toSorted((a, b) => b.total - b.used - (a.total - a.used));
  const spots: readonly Spot[] = isDocker ? ["attached"] : ["drive", "usb", "nas"];
  const usual: Spot = isDocker ? "attached" : best ? "drive" : "usb";
  const at = chosen ?? usual;
  const spot = spots.find((s) => s === at);
  // A second one there gets a number, since each needs a folder of its own.
  const free = (base: string) => { let path = base; for (let n = 2; used.includes(path.toLowerCase()); n++) path = `${base} ${n}`; return path; };
  const suggested = spot === "drive" && best ? free(`${withoutEnd(best.path)}${separatorOf(best.path)}${FOLDER}`) : "";
  const folder = typed[at] ?? suggested;
  const drive = spot ? driveOf(folder.trim(), drives) : null;
  return {
    c, spots, usual, at, spot, folder, drive, home, isDocker, room: drives.find((d) => driveOf(d.path, drives) === drive),
    pick: (next: string) => { setChosen(next); c.choose(spots.some((s) => s === next) ? "filesystem" : next); },
    // The card stays taken from then on: drives that become known later must not bring their own folder in its place.
    type: (path: string) => { setChosen(at); setTyped((all) => ({ ...all, [at]: path })); },
    /** What goes to kopia beside the fields. */
    given: (): Record<string, unknown> => (spot ? { path: folder.trim() } : {}),
  };
}
type NewPlace = ReturnType<typeof useNewPlace>;

/** Every kind of place at once, and what the chosen one needs. */
export function NewPlaceFields({ place, onPick, children }: { place: NewPlace; onPick?: () => void; /** Under a folder, where there is more to say about it. */ children?: React.ReactNode }) {
  const { t } = useTranslation(["setup", "connect"]);
  const { c, spots, usual, at, spot, folder, drive, home, isDocker, room } = place;
  const system = useSystem();
  const near = spots.map((id): Option<string> => ({
    id, icon: SPOTS[id], name: t(`setup:place.spots.${id}.name`), about: t(`setup:place.spots.${id}.about`), mark: id === usual && !isDocker && <Pill tone="ok">{t("connect:recommended")}</Pill>,
  }));
  const pick = (next: string) => { place.pick(next); onPick?.(); };
  return (
    <>
      <div className="@container space-y-2">
        <Options label={t("setup:place.label")} columns="three" value={spot ?? null} choices={near} onChoose={pick} />
        <h2 className="pt-1 text-xs font-medium">{t("setup:place.remote")}</h2>
        <Options label={t("setup:place.remote")} columns="three" className="phone:grid-cols-2" value={spot ? null : at} choices={useFar(c)} onChoose={pick} />
      </div>
      <div className="@container space-y-2.5">
        {spot ? (
          <>
            <Field label={t("setup:place.folder")}><FolderInput value={folder} placeholder={HINTS[system][spot]} onChange={place.type} /></Field>
            <Note>{room && drive && <span data-testid="place-free">{t("setup:place.free", { drive, size: format.size(room.total - room.used) })} </span>}{t("setup:place.made")}</Note>
            {home !== null && drive === home && <SameDrive drive={home} canChoose />}
            {children}
          </>
        ) : <Basics c={c} />}
      </div>
    </>
  );
}

/** Where a repository lies that is there already. */
export function ExistingKinds({ c, onPick }: { c: Connection; onPick: () => void }) {
  const { t } = useTranslation(["connect", "setup"]);
  const folder: Option<string>[] = c.offered.some((p) => p.key === "filesystem") ? [{ id: "filesystem", icon: HardDrives, name: t("connect:existing.folder"), about: t("connect:existing.folderAbout") }] : [];
  return <div className="@container"><Options label={t("connect:existing.where")} columns="three" className="phone:grid-cols-2" value={c.key} choices={[...folder, ...useFar(c)]} onChoose={(next) => { c.choose(next); onPick(); }} /></div>;
}
