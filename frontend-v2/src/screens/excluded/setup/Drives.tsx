import { CaretDown, HardDrive, Plus, X } from "@phosphor-icons/react";
import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import type { DrivesState, FolderChoice, ListedDrive, OtherComputer } from "@/data/drives";
import * as format from "@/format/format";
import { separatorOf, withoutEnd } from "@/format/paths";
import { showAddComputer, showEditComputer } from "@/panels/excluded/Computers";
import { Select } from "@/panels/settings/controls";
import { Button, IconButton } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { Fold } from "@/ui/Fold";
import { Help } from "@/ui/Help";
import { Pill } from "@/ui/panel/parts";
import { Check, Input, Note } from "@/ui/parts";
import { pickFolder } from "@/ui/pickFolder";
import { type Changes, type DriveDraft, driveOf } from "./draft";

const KEEPS = ["full", "latest", "skip"] as const;

/** Whether a folder lies on a drive, by that drive's rules for names. */
function isOn(drive: string, folder: string): boolean {
  const separator = separatorOf(drive);
  const same = (path: string) => (separator === "\\" ? path.replaceAll("/", "\\").toLowerCase() : path);
  const top = same(withoutEnd(drive));
  return same(folder).startsWith(top.endsWith(separator) ? top : top + separator) && same(withoutEnd(folder)) !== top;
}

/** Folders of a drive that are kept in another way than the rest. `isFar`: nobody can browse them from here. */
function Folders({ drive, isFar, folders, onChange }: { drive: ListedDrive; isFar: boolean; folders: readonly FolderChoice[]; onChange: (folders: FolderChoice[]) => void }) {
  const { t } = useTranslation("drives");
  const [typed, setTyped] = useState("");
  const [problem, setProblem] = useState("");
  const add = (path: string) => {
    if (!isOn(drive.path, path)) return setProblem(t("folder.wrong", { drive: withoutEnd(drive.path) }));
    if (folders.some((f) => withoutEnd(f.path).toLowerCase() === withoutEnd(path).toLowerCase())) return setProblem(t("folder.there"));
    setProblem("");
    setTyped("");
    onChange([...folders, { path: withoutEnd(path), keep: "skip" }]);
  };
  const browse = async () => {
    const path = await pickFolder(drive.path);
    if (path) add(path);
  };
  return (
    <div className="space-y-2 pr-3 pb-3 pl-9 text-xs" data-testid={`folders-${drive.id}`}>
      <Note>{t("folder.lead")}</Note>
      {folders.map((f) => (
        <div key={f.path} className="flex flex-wrap items-center gap-2">
          <span translate="no" title={f.path} className="min-w-40 flex-1 truncate font-mono">{f.path}</span>
          <Select value={f.keep} aria-label={t("folder.keep", { path: f.path })} title={t(`settings.${f.keep}`)} className="h-7 text-xs"
            onChange={(e) => onChange(folders.map((other) => (other === f ? { ...f, keep: e.target.value as FolderChoice["keep"] } : other)))}>
            {KEEPS.map((k) => <option key={k} value={k}>{t(`folder.${k}`)}</option>)}
          </Select>
          <IconButton icon={X} size={13} label={t("folder.remove", { path: f.path })} onClick={() => onChange(folders.filter((other) => other !== f))} />
        </div>
      ))}
      {isFar
        ? (
          <form className="flex gap-2" onSubmit={(e) => { e.preventDefault(); if (typed.trim()) add(typed.trim()); }}>
            <Input value={typed} aria-label={t("folder.typed")} placeholder={`${withoutEnd(drive.path)}${separatorOf(drive.path)}…`} spellCheck={false} onChange={(e) => { setTyped(e.target.value); setProblem(""); }} className="h-8 max-w-sm font-mono" />
            <Button type="submit" disabled={!typed.trim()} className="h-8 phone:h-10">{t("folder.addTyped")}</Button>
          </form>
        )
        : <Button icon={Plus} data-testid={`add-folder-${drive.id}`} onClick={() => void browse()}>{t("folder.add")}</Button>}
      {problem && <Note role="alert" className="text-danger">{problem}</Note>}
    </div>
  );
}

/** How a drive's list stands: "1,468,212 files · listed 2 hours ago · 8 snapshots · next scan in 22 hours". */
function useStanding(): (drive: ListedDrive, isSetUp: boolean) => string {
  const { t } = useTranslation("drives");
  return ({ list, next, on, here }, isSetUp) => {
    if (!list) return isSetUp && on ? t("drive.notYet") : "";
    const files = format.count(list.files);
    if (list.for_now) return t("drive.forNow", { files });
    return [
      t("drive.facts", { files, when: format.ago(list.fresh) }), t("drive.snapshots", { count: list.snapshots }), t("drive.takes", { size: format.size(list.record_bytes) }),
      ...(next && on && here ? [t("drive.next", { when: format.ago(next) })] : []),
    ].join(" · ");
  };
}

function DriveLine({ drive, isFar, isSetUp, draft, onChange }: { drive: ListedDrive; isFar: boolean; isSetUp: boolean; draft: DriveDraft; onChange: (draft: DriveDraft) => void }) {
  const { t } = useTranslation("drives");
  const [open, setOpen] = useState(false);
  const standing = useStanding()(drive, isSetUp);
  const count = draft.folders.length;
  return (
    <li data-testid={`drive-${drive.id}`} className="border-b border-bd-soft last:border-b-0">
      <div className="flex items-center gap-2.5 px-3 py-2 text-sm">
        <label className="flex min-w-0 flex-1 items-center gap-2.5 touch:min-h-11">
          <input type="checkbox" autoComplete="off" checked={draft.on} onChange={(e) => onChange({ ...draft, on: e.target.checked })} />
          <HardDrive size={17} className="shrink-0 text-muted" />
          <span className="min-w-0 flex-1">
            <span className="flex flex-wrap items-center gap-x-2">
              <span translate="no" className="font-medium break-all">{withoutEnd(drive.path) || drive.path}</span>
              <span className="text-xs text-muted">{drive.here ? [t(`kind.${drive.kind ?? "unknown"}`), ...(drive.used === null ? [] : [t("drive.used", { size: format.size(drive.used) })])].join(" · ") : t("drive.away")}</span>
              {drive.is_new && <Pill tone="accent">{t("drive.new")}</Pill>}
            </span>
            {standing && <span className="block text-xs text-muted tabular-nums">{standing}</span>}
            {drive.error && <span className="block text-xs break-words text-warn">{t("drive.failed", { reason: drive.error })}</span>}
          </span>
        </label>
        {draft.on && <Button look="quiet" aria-expanded={open} onClick={() => setOpen(!open)}>{count ? t("drive.foldersCount", { count }) : t("drive.folders")}<CaretDown size={12} className={cn("transition-transform", open && "rotate-180")} /></Button>}
      </div>
      <Fold open={open && draft.on}><Folders drive={drive} isFar={isFar} folders={draft.folders} onChange={(folders) => onChange({ ...draft, folders })} /></Fold>
    </li>
  );
}

function ComputerHead({ computer }: { computer: OtherComputer }) {
  const { t } = useTranslation("drives");
  const { name, here, heard, joined, is_old: isOld } = computer;
  const state = !joined ? t("computer.left") : isOld ? t("computer.old") : here ? t("computer.connected") : heard ? t("computer.silent", { when: format.ago(heard) }) : t("computer.never");
  return (
    <div className="mt-3 mb-1 flex flex-wrap items-center gap-x-2 text-sm">
      <h3 translate="no" className="font-medium">{name}</h3>
      <span className={cn("flex-1 text-xs", isOld ? "text-warn" : here && joined ? "text-ok" : "text-muted")}>{state}</span>
      <Button look="quiet" onClick={() => showEditComputer(computer)}>{t("computer.edit")}</Button>
    </div>
  );
}

/** Which drives have a list, those of other computers among them. */
export function Drives({ state, changes, change }: { state: DrivesState; changes: Changes; change: (next: Partial<Changes>) => void }) {
  const { t } = useTranslation("drives");
  const list = (drives: readonly ListedDrive[], isFar: boolean): ReactNode => (drives.length
    ? <ul className="rounded-md border border-bd">{drives.map((d) => <DriveLine key={d.id} drive={d} isFar={isFar} isSetUp={state.set_up} draft={driveOf(changes, d)} onChange={(draft) => change({ drives: { ...changes.drives, [d.id]: draft } })} />)}</ul>
    : <Note>{t("drive.none")}</Note>);
  const everything = changes.options.everything ?? state.options.everything;
  return (
    <div className="space-y-2.5">
      {state.computers.length > 0 && <h3 className="text-sm font-medium">{t("computer.here")}</h3>}
      {list(state.drives, false)}
      {state.computers.map((c) => <div key={c.id} data-testid={`computer-${c.id}`}><ComputerHead computer={c} />{list(c.drives, true)}</div>)}
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <Button icon={Plus} data-testid="add-computer" onClick={showAddComputer}>{t("computer.add")}</Button>
        {state.has_everything && !state.set_up && <span className="flex items-center gap-1.5"><Check checked={everything} data-testid="use-everything" onChange={(e) => change({ options: { ...changes.options, everything: e.target.checked } })}>{t("everything")}</Check><Help>{t("everythingTip")}</Help></span>}
      </div>
    </div>
  );
}
