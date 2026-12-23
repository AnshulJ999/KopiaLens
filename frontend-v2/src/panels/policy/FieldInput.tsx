import { X } from "@phosphor-icons/react";
import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { notifyWarning } from "@/ui/notice";
import { Input, LateInput, Segments } from "@/ui/parts";
import { clock, type Field, INTERVALS, intervalOf, inUnits, readClock, type Script, type TimeOfDay, useSizeUnits } from "./values";

interface Props {
  field: Field;
  /** What this policy says itself; nothing when it takes the value from above. */
  value: unknown;
  onChange: (value: unknown) => void;
  disabled: boolean;
  /** For a choice from a list that depends on the repository. */
  options: readonly string[];
  /** What each cron line means, or why it can't be used. */
  below?: ReactNode;
}

const BOX = "h-8 text-xs phone:h-10";
const SELECT = "h-8 max-w-full rounded-md border border-bd bg-surface2 px-2 text-xs disabled:opacity-45 phone:h-10 phone:text-base";
const whole = (text: string): number | null | undefined => {
  if (!text.trim()) return null;
  const n = Number(text);
  return Number.isFinite(n) && n >= 0 ? Math.round(n) : undefined;
};

function Size({ field, value, onChange, disabled }: Props) {
  const { t } = useTranslation("policy");
  const units = useSizeUnits();
  const [picked, setPicked] = useState<string | null>(null);
  const known = typeof value === "number" && value > 0 ? inUnits(value, units) : { amount: "", unit: units[2] };
  const unit = units.find((u) => u.name === picked) ?? known.unit;
  const amount = typeof value === "number" && value > 0 && unit ? String(Math.round((value / unit.bytes) * 100) / 100) : "";
  const set = (text: string, by = unit) => { const n = text.trim() ? Number(text) : null; if (n === null) onChange(null); else if (Number.isFinite(n) && n >= 0) onChange(Math.round(n * (by?.bytes ?? 1))); };
  return (
    <span className="flex items-center gap-1">
      <LateInput type="number" min={0} step="any" value={amount} onCommit={(text) => set(text)} placeholder={t("inherit")} aria-label={field.label} disabled={disabled} className={cn(BOX, "w-24 text-right")} />
      <select value={unit?.name} disabled={disabled} aria-label={t("unit")} className={SELECT} onChange={(e) => { setPicked(e.target.value); if (amount) set(amount, units.find((u) => u.name === e.target.value)); }}>
        {units.map((u) => <option key={u.name}>{u.name}</option>)}
      </select>
    </span>
  );
}

function Times({ field, value, onChange, disabled }: Props) {
  const { t } = useTranslation(["policy", "common"]);
  const times = (value ?? []) as readonly TimeOfDay[];
  const [typed, setTyped] = useState("");
  const add = () => {
    const time = readClock(typed);
    if (!time) return notifyWarning(t("times.format"));
    if (!times.some((x) => clock(x) === clock(time))) onChange([...times, time].toSorted((a, b) => a.hour - b.hour || a.min - b.min));
    setTyped("");
  };
  return (
    <span className="flex flex-wrap items-center gap-1">
      {times.map((x) => <span key={clock(x)} className="kl-pill font-mono">{clock(x)}<button type="button" aria-label={t("times.remove", { time: clock(x) })} className="tap ml-1 align-middle" onClick={() => onChange(times.filter((y) => y !== x))}><X size={10} /></button></span>)}
      <Input value={typed} onChange={(e) => setTyped(e.target.value)} onKeyDown={(e) => { if (e.key === "Enter") add(); }} placeholder="HH:MM" aria-label={field.label} disabled={disabled} className={cn(BOX, "w-20 font-mono")} />
      <Button look="quiet" disabled={disabled} onClick={add}>{t("add")}</Button>
    </span>
  );
}

function ScriptBoxes({ field, value, onChange, disabled }: Props) {
  const { t } = useTranslation("policy");
  const script = (value ?? {}) as Script;
  const set = (part: Partial<Record<keyof Script, unknown>>) => {
    const next = Object.fromEntries(Object.entries({ ...script, ...part }).filter(([, v]) => v !== undefined && v !== ""));
    onChange(next.path || next.script ? next : null);
  };
  return (
    <div className="grid w-full grid-cols-2 gap-1">
      <LateInput value={script.path ?? ""} onCommit={(path) => set({ path: path.trim() })} placeholder={t("script.path")} aria-label={`${field.label}: ${t("script.path")}`} disabled={disabled} spellCheck={false} className={cn(BOX, "col-span-2 font-mono")} />
      <LateInput value={(script.args ?? []).join(" ")} onCommit={(text) => set({ args: text.trim() ? text.trim().split(" ").filter(Boolean) : undefined })} placeholder={t("script.args")} aria-label={`${field.label}: ${t("script.args")}`} disabled={disabled} spellCheck={false} className={cn(BOX, "col-span-2 font-mono")} />
      <LateInput type="number" min={0} value={script.timeout === undefined ? "" : String(script.timeout)} onCommit={(text) => set({ timeout: whole(text) ?? undefined })} placeholder={t("script.timeout")} aria-label={`${field.label}: ${t("script.timeout")}`} disabled={disabled} className={BOX} />
      <select value={script.mode ?? ""} onChange={(e) => set({ mode: e.target.value })} aria-label={`${field.label}: ${t("script.mode")}`} disabled={disabled} className={SELECT}>
        <option value="">{t("script.must")}</option><option value="optional">{t("script.optional")}</option><option value="async">{t("script.async")}</option>
      </select>
    </div>
  );
}

function Lines({ field, value, onChange, disabled, below }: Props) {
  const { t } = useTranslation("policy");
  const text = ((value ?? []) as string[]).join("\n");
  const [typed, setTyped] = useState<string | null>(null);
  const commit = () => { if (typed !== null) onChange(typed.split("\n").map((l) => l.trim()).filter(Boolean)); setTyped(null); };
  return (
    <div className="w-full space-y-1">
      <textarea rows={2} value={typed ?? text} onChange={(e) => setTyped(e.target.value)} onBlur={commit} placeholder={t("cron.hint")} aria-label={field.label} disabled={disabled} spellCheck={false} autoComplete="off"
        className="w-full rounded-md border border-bd bg-surface2 px-2 py-1 font-mono text-xs disabled:opacity-45 phone:text-base" />
      {below}
    </div>
  );
}

const NOTHING = "";

/** The control for one of a policy's settings. Left empty, the policy takes the value of the one above. */
export function FieldInput(props: Props) {
  const { t } = useTranslation("policy");
  const { field, value, onChange, disabled, options } = props;
  const named = { "aria-label": field.label, disabled };
  switch (field.type) {
    case "int": case "loglevel":
      return <LateInput type="number" min={0} {...(field.type === "loglevel" && { max: 10 })} value={typeof value === "number" ? String(value) : ""} placeholder={t("inherit")} {...named} className={cn(BOX, "w-28 text-right")}
        onCommit={(text) => { const n = whole(text); if (n !== undefined) onChange(n); }} />;
    case "bool":
      return <Segments label={field.label} value={value === true ? "yes" : value === false ? "no" : "inherit"} onChoose={(id) => onChange(id === "inherit" ? null : id === "yes")}
        choices={[{ id: "inherit", label: t("value.inherit") }, { id: "yes", label: t("value.yes") }, { id: "no", label: t("value.no") }]} />;
    case "flag":
      return <Segments label={field.label} value={value ? "on" : "off"} onChoose={(id) => onChange(id === "on" ? true : null)} choices={[{ id: "off", label: t("value.off") }, { id: "on", label: t("value.on") }]} />;
    case "vss":
      return <Segments label={field.label} value={typeof value === "number" ? String(value) : "inherit"} onChoose={(id) => onChange(id === "inherit" ? null : Number(id))}
        choices={[{ id: "inherit", label: t("value.inherit") }, { id: "0", label: t("value.never") }, { id: "2", label: t("value.whenAvailable") }, { id: "1", label: t("value.always") }]} />;
    case "bytes": return <Size {...props} />;
    case "interval": {
      const now = typeof value === "number" && value > 0 ? value : null;
      return (
        <select value={now ?? NOTHING} onChange={(e) => onChange(e.target.value ? Number(e.target.value) : null)} {...named} className={SELECT}>
          <option value={NOTHING}>{t("value.notSet")}</option>
          {[...INTERVALS, ...(now && !INTERVALS.includes(now) ? [now] : [])].map((s) => { const { unit, count } = intervalOf(s); return <option key={s} value={s}>{t(`everyOption.${unit}`, { count })}</option>; })}
        </select>
      );
    }
    case "select":
      return <select value={typeof value === "string" ? value : NOTHING} onChange={(e) => onChange(e.target.value || null)} {...named} className={SELECT}><option value={NOTHING}>{t("value.inherit")}</option>{options.map((o) => <option key={o}>{o}</option>)}</select>;
    case "strlist":
      return <LateInput value={((value ?? []) as string[]).join(", ")} onCommit={(text) => onChange([...new Set(text.split(",").map((s) => s.trim()).filter(Boolean))])} wait={800} placeholder={t("listHint")} spellCheck={false} {...named} className={cn(BOX, "font-mono")} />;
    case "tod": return <Times {...props} />;
    case "cron": return <Lines {...props} />;
    case "action": return <ScriptBoxes {...props} />;
  }
}
