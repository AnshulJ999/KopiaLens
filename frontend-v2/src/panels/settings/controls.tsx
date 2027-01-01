import { Switch } from "@base-ui/react/switch";
import { type ComponentProps, useState } from "react";
import { useTranslation } from "react-i18next";
import * as format from "@/format/format";
import { useDesign } from "@/look/design";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { Input, Segments } from "@/ui/parts";
import { fieldOf, type Key } from "./fields";
import { useNames } from "./names";
import { saveSetting } from "./values";

/** As high as the buttons beside it. */
export const HIGH = "h-8 text-(length:--fs-md) phone:h-10";

export const Select = ({ className, ...rest }: ComponentProps<"select">) => (
  <select autoComplete="off" {...rest} className={cn(HIGH, "max-w-full min-w-0 rounded-md border border-bd bg-surface2 px-2 disabled:opacity-45 phone:text-base", className)} />
);

export const SetButton = ({ className, ...rest }: ComponentProps<typeof Button>) => <Button {...rest} className={cn(HIGH, "px-3", className)} />;

/** Something that is on or off. */
export function OnOff({ on, label, onChange, disabled, words, ...rest }: {
  on: boolean; label: string; onChange: (on: boolean) => void; disabled?: boolean; words?: readonly [on: string, off: string]; "data-testid"?: string;
}) {
  const { t } = useTranslation("settings");
  const look = useDesign<"button" | "switch">("setswitch", "button");
  if (look === "switch") {
    return (
      <Switch.Root checked={on} disabled={disabled} aria-label={label} onCheckedChange={onChange} {...rest}
        className="tap relative h-5 w-9 shrink-0 cursor-pointer rounded-full border border-bd bg-bd transition-colors data-checked:border-ok-solid data-checked:bg-ok-solid data-disabled:cursor-default data-disabled:opacity-45">
        <Switch.Thumb className="block size-4 translate-x-px rounded-full bg-white shadow transition-transform data-checked:translate-x-[1.0625rem]" />
      </Switch.Root>
    );
  }
  return <SetButton aria-pressed={on} aria-label={label} disabled={disabled} onClick={() => onChange(!on)} {...rest}>{words ? words[on ? 0 : 1] : t(on ? "on" : "off")}</SetButton>;
}

/** Saves what was typed when it is left, or with Enter. Escape puts back what was there. */
export function SavedInput({ value, onSave, className, ...rest }: Omit<ComponentProps<"input">, "value"> & { value: string; onSave: (text: string) => void }) {
  const [typed, setTyped] = useState<string | null>(null);
  const save = () => {
    if (typed === null) return;
    setTyped(null);
    if (typed !== value) onSave(typed);
  };
  return (
    <Input {...rest} value={typed ?? value} spellCheck={false} onChange={(e) => setTyped(e.target.value)} onBlur={save}
      onKeyDown={(e) => {
        if (e.key === "Enter") save();
        if (e.key === "Escape" && typed !== null) { e.stopPropagation(); setTyped(null); }
      }}
      className={cn(HIGH, className)} />
  );
}

const UNITS = { seconds: 1, minutes: 60, hours: 3600 } as const;
type Unit = keyof typeof UNITS;
const unitFor = (seconds: number): Unit => (seconds >= 3600 && seconds % 3600 === 0 ? "hours" : seconds >= 60 && seconds % 60 === 0 ? "minutes" : "seconds");

/** A length of time as a number and a unit. Another unit shows the same time in it, and changes nothing. */
function Length({ seconds, min, label, onSave }: { seconds: number; min: number; label: string; onSave: (seconds: number) => void }) {
  const { t } = useTranslation("settings");
  const [chosen, setChosen] = useState<{ of: number; unit: Unit }>({ of: seconds, unit: unitFor(seconds) });
  const unit = chosen.of === seconds ? chosen.unit : unitFor(seconds);
  const shown = Math.round((seconds / UNITS[unit]) * 100) / 100;
  return (
    <span className="flex items-center gap-2">
      <SavedInput type="number" step="any" min={min / UNITS[unit]} value={String(shown)} aria-label={`${label}: ${t("amount")}`} className="w-24"
        onSave={(text) => {
          const next = Math.max(min, Math.round(Number(text || 0) * UNITS[unit]));
          setChosen({ of: next, unit });
          onSave(next);
        }} />
      <Select value={unit} aria-label={`${label}: ${t("unit")}`} onChange={(e) => setChosen({ of: seconds, unit: e.target.value as Unit })}>
        {Object.keys(UNITS).map((u) => <option key={u} value={u}>{t(`units.${u as Unit}`)}</option>)}
      </Select>
    </span>
  );
}

const TIMES = ["02:00", "08:00", "20:00"] as const;

/** A time of the day: three usual ones, or any other. `named`: with their names, for someone who sees this for the first time. */
export function DayTime({ value, label, onSave, disabled = false, named = false }: { value: string; label: string; onSave: (time: string) => void; disabled?: boolean; named?: boolean }) {
  const { t } = useTranslation("settings");
  const [own, setOwn] = useState(false);
  const usual = TIMES.find((x) => x === value);
  const isOwn = own || !usual;
  return (
    <span className="flex flex-wrap items-center gap-2">
      <Segments tall="form" label={label} value={isOwn ? "own" : usual} onChoose={(id) => { setOwn(id === "own"); if (id !== "own") onSave(id); }}
        choices={[...TIMES.map((id) => {
          const name = t(`times.${id === "02:00" ? "night" : id === "08:00" ? "morning" : "evening"}`);
          const time = format.timeOfDay(id);
          return { id, label: named ? `${name}, ${time}` : time, tip: named ? undefined : name, off: disabled };
        }), { id: "own" as const, label: t("custom"), off: disabled }]} />
      {isOwn && <SavedInput type="time" value={value} disabled={disabled} aria-label={t("customTime")} onSave={onSave} className="w-28" />}
    </span>
  );
}

/** One of a few buttons, for what is chosen by its look. */
export const Pick = ({ on, className, ...rest }: ComponentProps<"button"> & { on: boolean }) => (
  <button type="button" aria-pressed={on} {...rest}
    className={cn("flex h-8 items-center gap-2 rounded-md border px-2.5 text-xs hover:bg-hover touch:h-11", on ? "border-fg bg-sel font-medium" : "border-bd", className)} />
);

/** The control a setting's kind asks for. `names`: what some choices are called here. `only`: the ones that make sense here. */
export function Control({ name, value, names, only, className, disabled, placeholder }: {
  name: Key; value: unknown; names?: Readonly<Record<string, string>> | undefined; only?: readonly (string | number)[] | undefined; className?: string | undefined; disabled?: boolean | undefined; placeholder?: string | undefined;
}) {
  const field = fieldOf(name);
  const { labelOf, choiceOf, noteOf } = useNames();
  const label = labelOf(name);
  const save = (next: unknown) => void saveSetting(name, next);
  const named = { "aria-label": label, "data-testid": `set-${name}`, disabled };
  switch (field.kind) {
    case "switch": return <OnOff on={!!value} label={label} onChange={save} disabled={!!disabled} data-testid={`set-${name}`} />;
    case "time": return <Length seconds={Number(value) || 0} min={field.min ?? 0} label={label} onSave={save} />;
    case "number": return <SavedInput type="number" min={field.min} max={field.max} step={field.step} value={String(value ?? "")} {...named} onSave={save} className={cn("w-28", className)} />;
    case "pick": {
      const offered = (only ?? field.of).map(String);
      const now = String(value ?? "");
      return (
        <Select {...named} value={now} onChange={(e) => save(e.target.value)} className={className} title={noteOf(name) ? undefined : label}>
          {(offered.includes(now) ? offered : [...offered, now]).map((id) => <option key={id} value={id}>{names?.[id] ?? choiceOf(name, id)}</option>)}
        </Select>
      );
    }
    default: return <SavedInput {...named} placeholder={placeholder} value={Array.isArray(value) ? value.join(", ") : String(value ?? "")} onSave={save} className={cn("w-72", className)} />;
  }
}
