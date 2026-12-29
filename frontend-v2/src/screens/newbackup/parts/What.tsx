import { X } from "@phosphor-icons/react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { appQuery } from "@/data/app";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { withoutEnd } from "@/format/paths";
import { fullFolder } from "@/panels/policy/targets";
import { Pick } from "@/panels/settings/controls";
import { Button, IconButton } from "@/ui/Button";
import { ItemIcon } from "@/ui/icons/fileIcon";
import { Callout, Input, Note } from "@/ui/parts";
import { pickFolder } from "@/ui/pickFolder";
import { Whole } from "@/ui/Whole";
import { addFolder, choose, dropFolder, isInside, isSame, isTaken, type SetId, takeSet } from "../choices";
import { type FolderFacts, type Places, placesQuery, useSystem } from "../facts";
import { ruleFor } from "../plan";
import type { Plan } from "../usePlan";

const MINE = ["documents", "pictures", "desktop", "music", "videos", "saves"];
const APPS = [...MINE, "downloads", "apps"];

/** The usual things to back up on this computer; only the ones it has. */
export function setsOf(places: Places | undefined): { id: SetId; name: string; folders: string[] }[] {
  if (!places) return [];
  const { home, folders, drives } = places;
  const paths = (ids: readonly string[]) => folders.filter((f) => ids.includes(f.id)).map((f) => f.path);
  const drive = home ? drives.find((d) => isInside(home, d.path)) : undefined;
  return [
    { id: "mine" as const, name: "", folders: paths(MINE) },
    { id: "apps" as const, name: "", folders: paths(APPS) },
    { id: "user" as const, name: home, folders: home ? [home] : [] },
    // In a container there is no user, so every folder attached to it is offered instead.
    ...(home ? (drive ? [drive] : []) : drives).map((d) => ({ id: "drive" as const, name: withoutEnd(d.path) || d.path, folders: [d.path] })),
  ].filter((s) => s.folders.length > 0 && (s.id !== "apps" || s.folders.length > paths(MINE).length));
}

function Folder({ folder, places }: { folder: FolderFacts; places: Places | undefined }) {
  const { t } = useTranslation(["newbackup", "files"]);
  const { path, problem, size, files, snapshots, within } = folder;
  const known = places?.folders.find((f) => isSame(f.path, path));
  const name = known ? t(`newbackup:what.folder.${known.id}`) : places && isSame(places.home, path) ? t("newbackup:what.home") : null;
  return (
    <li data-testid="backup-folder" className="flex items-center gap-2.5 border-b border-bd-soft px-3 py-1.5 text-sm last:border-b-0">
      <ItemIcon path={path} folder />
      <span className="min-w-0 flex-1">
        {name && <span className="mr-2 font-medium">{name}</span>}<span translate="no"><Whole className={name ? "text-xs text-muted phone:block" : "font-medium"}>{path}</Whole></span>
        {problem ? <span role="alert" className="block text-xs text-danger">{problem}</span>
          : snapshots > 0 ? <span className="block text-xs text-muted">{t("newbackup:what.here", { count: snapshots })}</span>
            : within !== null && <span className="block text-xs text-muted">{t("newbackup:what.within", { folder: within })}</span>}
      </span>
      {files !== null && <span className="shrink-0 text-xs text-muted tabular-nums phone:hidden">{t("files:count", { count: files, shown: format.count(files) })}</span>}
      <span className="w-20 shrink-0 text-right whitespace-nowrap tabular-nums">{size === null ? folder.isMeasuring && !problem ? <span className="text-muted">…</span> : "—" : format.size(size)}</span>
      <IconButton icon={X} size={14} label={t("newbackup:what.drop")} onClick={() => dropFolder(path)} />
    </li>
  );
}

/** What to back up: the usual folders with one click, or any others. */
export function What({ repo, folders, choices }: Plan) {
  const { t } = useTranslation(["newbackup", "folders"]);
  const { data: places } = useTabQuery(placesQuery(repo));
  const { data: held } = useTabQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo)?.storage?.config?.path });
  const [typed, setTyped] = useState("");
  const [problem, setProblem] = useState("");
  const windows = useSystem() === "windows";
  const add = (path: string) => {
    if (!path.trim()) return;
    const folder = fullFolder(path);
    const outer = folder && addFolder(folder);
    setProblem(!folder ? t("newbackup:what.wrong") : outer ? t("newbackup:what.covered", { folder: outer }) : "");
    if (folder && !outer) setTyped("");
  };
  // A backup that holds its own repository copies every earlier backup again.
  const around = held ? choices.folders.find((f) => isSame(held, f) || isInside(held, f)) : undefined;
  const rule = held && around !== undefined && !isSame(held, around) ? ruleFor(held, around) : null;
  const sets = setsOf(places);
  // A bigger set can be what was taken as well, once the rest of it was added by hand.
  const taken = sets.findLast((s) => isTaken(choices, s.folders));
  return (
    <div className="space-y-2.5">
      <div className="flex flex-wrap gap-1.5">
        {sets.map((s) => (
          <Pick key={s.id + s.name} on={s === taken} data-testid={`set-${s.id}`} title={t(`newbackup:what.about.${s.id}`, { path: s.name })} onClick={() => { const outer = takeSet(s.folders); setProblem(outer ? t("newbackup:what.covered", { folder: outer }) : ""); }}>
            {t(`newbackup:what.set.${s.id}`, { path: s.name })}
          </Pick>
        ))}
      </div>
      {folders.length > 0
        ? <ul className="rounded-md border border-bd">{folders.map((f) => <Folder key={f.path} folder={f} places={places} />)}</ul>
        : <p className="rounded-md border border-dashed border-bd px-3 py-3 text-xs text-muted">{t(sets.length ? "newbackup:what.none" : "newbackup:what.noneAtAll")}</p>}
      <form className="flex gap-2" onSubmit={(e) => { e.preventDefault(); add(typed); }}>
        <Input value={typed} onChange={(e) => { setTyped(e.target.value); setProblem(""); }} aria-label={t("newbackup:what.path")} data-testid="backup-path" spellCheck={false}
          placeholder={t(windows ? "newbackup:what.hintWindows" : "newbackup:what.hint")} className="h-8 max-w-sm font-mono" />
        <Button type={typed ? "submit" : "button"} className="h-8 phone:h-10" data-testid="add-folder" onClick={typed ? undefined : () => void pickFolder("").then((path) => { if (path) add(path); })}>{t(typed ? "newbackup:what.add" : "folders:browse")}</Button>
      </form>
      {problem && <Note role="alert" className="text-danger">{problem}</Note>}
      {held && around !== undefined && !(rule && choices.rules.includes(rule)) && (
        <Callout danger role="alert" className="flex flex-wrap items-center gap-2">
          <span className="min-w-60 flex-1">{t("newbackup:what.holdsRepo", { path: held })}</span>
          {rule && <Button onClick={() => choose({ rules: [...choices.rules, rule] })}>{t("newbackup:what.leaveRepo")}</Button>}
        </Callout>
      )}
    </div>
  );
}
