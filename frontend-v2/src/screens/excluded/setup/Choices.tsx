import { useTranslation } from "react-i18next";
import type { DrivesState } from "@/data/drives";
import { HIGH, SavedInput, Select } from "@/panels/settings/controls";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { Callout, Field, Input, Note } from "@/ui/parts";
import { pickFolder } from "@/ui/pickFolder";
import { type Changes, copyOf, type Group, type Options, optionsOf } from "./draft";

export const EVERY = [1, 6, 12, 24, 72, 168, 0] as const;
const KEPT = ["hourly", "daily", "weekly", "monthly", "yearly"] as const;
const GROUPS: readonly Group[] = ["temp", "caches", "dev", "system"];
const MOST = 1000;

export interface PartProps {
  state: DrivesState;
  changes: Changes;
  change: (next: Partial<Changes>) => void;
  /** Why the folder for the copy can't be used, once the server has said so. */
  refused: string;
}

const useOptions = ({ state, changes, change }: PartProps): [Options, (next: Partial<Options>) => void] =>
  [optionsOf(state, changes), (next) => change({ options: { ...changes.options, ...next } })];

/** How often the drives are listed, and how many of the lists stay. */
export function When(props: PartProps) {
  const { t } = useTranslation("drives");
  const [{ every_hours: every, keep }, choose] = useOptions(props);
  const known = EVERY.find((e) => e === every) ?? 24;
  return (
    <div className="space-y-4">
      <div className="space-y-1.5">
        <Select value={known} aria-label={t("when.label")} data-testid="scan-every" onChange={(e) => choose({ every_hours: Number(e.target.value) })}>
          {EVERY.map((e) => <option key={e} value={e}>{t(`when.${e}`)}</option>)}
        </Select>
        <Note>{t(known ? "when.note" : "when.noteNever")}</Note>
      </div>
      <div className="space-y-1.5">
        <h3 className="text-sm font-medium">{t("keep.title")}</h3>
        <div className="flex flex-wrap gap-3">
          {KEPT.map((kind) => (
            <Field key={kind} label={t(`keep.${kind}`)}>
              <SavedInput type="number" min={0} max={MOST} value={String(keep[kind])} data-testid={`keep-${kind}`} className="w-20"
                onSave={(text) => choose({ keep: { ...keep, [kind]: Math.min(MOST, Math.max(0, Math.round(Number(text)) || 0)) } })} />
            </Field>
          ))}
        </div>
        <Note>{t("keep.note")}</Note>
      </div>
    </div>
  );
}

const LINE = "flex items-start gap-2.5 px-3 py-2 text-sm";

/** Something to tick, with a line about it. */
function Tick({ on, name, about, onChange, off, ...rest }: { on: boolean; name: string; about: string; onChange?: (on: boolean) => void; off?: boolean; "data-testid"?: string }) {
  return (
    <label className={LINE}>
      <input type="checkbox" autoComplete="off" checked={on} disabled={!!off} onChange={(e) => onChange?.(e.target.checked)} className="mt-1" {...rest} />
      <span className="min-w-0 flex-1"><span className="font-medium">{name}</span><span className="block text-xs text-muted">{about}</span></span>
    </label>
  );
}

/** Groups of folders of which only the newest files are kept. */
export function Latest(props: PartProps) {
  const { t } = useTranslation(["drives", "newbackup"]);
  const [{ groups }, choose] = useOptions(props);
  return (
    <div className="space-y-2.5">
      <Note>{t("drives:latest.lead")}</Note>
      <ul className="rounded-md border border-bd [&>li]:border-b [&>li]:border-bd-soft [&>li:last-child]:border-b-0">
        {GROUPS.map((g) => (
          <li key={g}><Tick on={groups.includes(g)} name={t(`newbackup:leave.list.${g}.name`)} about={t(`newbackup:leave.list.${g}.about`)} data-testid={`latest-${g}`}
            onChange={(on) => choose({ groups: on ? [...groups, g] : groups.filter((other) => other !== g) })} /></li>
        ))}
        <li><Tick on off name={t("drives:latest.repositories")} about={t("drives:latest.repositoriesAbout")} /></li>
      </ul>
    </div>
  );
}

export function Prints(props: PartProps) {
  const { t } = useTranslation("drives");
  const [{ prints, read_files: reads }, choose] = useOptions(props);
  return (
    <div className="space-y-2.5">
      <Note>{t("prints.lead")}</Note>
      <div className="divide-y divide-bd-soft rounded-md border border-bd">
        <Tick on={prints} name={t("prints.backups")} about={t("prints.backupsAbout")} data-testid="prints-backups" onChange={(on) => choose({ prints: on })} />
        <Tick on={reads} name={t("prints.read")} about={t("prints.readAbout")} data-testid="prints-read" onChange={(on) => choose({ read_files: on })} />
      </div>
    </div>
  );
}

/** A copy of all of KopiaLens's own data, for the day this disk fails. */
export function Copy({ state, changes, change, refused }: PartProps) {
  const { t } = useTranslation("drives");
  const copy = copyOf(state, changes);
  const { dir, same_disk: isSameDisk, suggested, locked } = state.copy;
  const browse = async () => {
    const folder = await pickFolder(copy.dir);
    if (folder) change({ copy: { on: true, dir: folder } });
  };
  return (
    <div className="space-y-2.5">
      <div className="rounded-md border border-bd">
        <Tick on={copy.on} name={t("copy.on")} about={t("copy.about")} data-testid="copy-on" onChange={(on) => change({ copy: { ...copy, on } })} />
        {copy.on && (
          <div className="flex flex-wrap items-center gap-2 px-3 pb-3 pl-9">
            <Input value={copy.dir} aria-label={t("copy.folder")} data-testid="copy-dir" spellCheck={false} onChange={(e) => change({ copy: { on: true, dir: e.target.value } })} className={cn(HIGH, "min-w-52 flex-1 font-mono text-xs")} />
            <Button className={HIGH} onClick={() => void browse()}>{t("copy.browse")}</Button>
            {refused && <Note role="alert" data-testid="copy-refused" className="w-full text-danger">{refused}</Note>}
          </div>
        )}
      </div>
      {copy.on && isSameDisk && copy.dir === dir && <Callout>{t("copy.sameDisk")}</Callout>}
      {suggested === null && !dir && <Note>{t("copy.noOther")}</Note>}
      {copy.on && <Note data-testid="copy-passwords">{t(locked ? "copy.locked" : "copy.open")}</Note>}
    </div>
  );
}
