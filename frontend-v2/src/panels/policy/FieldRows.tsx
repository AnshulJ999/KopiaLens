import { useQuery } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { fieldsQuery, type FieldChange, GLOBAL, targetOf } from "@/data/policies";
import { usePolicyName } from "@/panels/exclude/names";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { Help } from "@/ui/Help";
import { Note } from "@/ui/parts";
import { FieldInput } from "./FieldInput";
import type { Editing } from "./useEditing";
import { type Field, useShown, valueAt } from "./values";

const GRID = "grid grid-cols-[minmax(12rem,1.1fr)_minmax(13rem,1fr)_minmax(11rem,1fr)] gap-2.5 px-2.5 py-1.75 @max-2xl:grid-cols-2 @max-2xl:gap-x-2.5 @max-2xl:gap-y-1.5";
/** On a narrow page the name takes the line, with the control and what is in effect under it. */
const LINE = "@max-2xl:col-span-2";

const WIDE: ReadonlySet<Field["type"]> = new Set(["strlist", "cron", "action", "tod", "vss"]);

/** The frame of a section's settings: the name, the control, and what is in effect. */
export function FieldTable({ several, children }: { several?: boolean; children: ReactNode }) {
  const { t } = useTranslation("policy");
  return (
    <div className="@container rounded-md border border-bd bg-surface">
      <div className={cn(GRID, "border-b border-bd text-(length:--fs-xs) text-muted @max-2xl:hidden")}>
        <span>{t("head.setting")}</span><span className="flex items-center gap-1">{t(several ? "head.newValue" : "head.thisPolicy")}<Help>{t(several ? "head.newValueTip" : "head.thisPolicyTip")}</Help></span><span>{t("head.inEffect")}</span>
      </div>
      {children}
    </div>
  );
}

export function FieldRow({ field, changed, control, effect, lock }: { field: Field; changed: boolean; control: ReactNode; effect: ReactNode; lock?: string }) {
  return (
    <div data-field-row={field.path} className={cn(GRID, "border-b border-bd-soft text-(length:--fs-sm) transition-colors last:border-b-0", changed && "bg-warn-bg shadow-[inset_3px_0_0_var(--warn)]")}>
      <div className={LINE}><p className="font-medium">{field.label}</p>{field.help && <Note>{field.help}</Note>}</div>
      <div className={cn("flex min-w-0 flex-wrap items-center gap-1.5", WIDE.has(field.type) && LINE)}>{control}</div>
      <div className="tabular-nums">{effect}</div>
      {lock && <Note className="col-start-2 col-end-4 @max-2xl:col-start-1">{lock}</Note>}
    </div>
  );
}

/** One policy's settings of a section. */
export function Fields({ e, fields }: { e: Editing; fields: readonly Field[] }) {
  return <FieldTable>{fields.map((field) => <OwnRow key={field.path} e={e} field={field} />)}</FieldTable>;
}

function OwnRow({ e, field }: { e: Editing; field: Field }) {
  const { t } = useTranslation("policy");
  const { shown, cronWords } = useShown();
  const policyName = usePolicyName(e.repo);
  const { resolved, draft } = e;
  const { path } = field;
  const changed = path in draft.fields;
  const saved = valueAt(resolved?.defined, path);
  const value = changed ? draft.fields[path] : saved;
  const effective = valueAt(resolved?.effective, path);
  const from = resolved ? targetOf(resolved.definition[path] ?? "(global)") : GLOBAL;
  const here = resolved ? targetOf(resolved.target) : e.target;
  const isInGlobal = valueAt(resolved?.global_defined, path) !== undefined;
  const isDefault = from === GLOBAL && !isInGlobal;
  const isHere = from === here && !isDefault;
  const origin = isHere ? t("from.here") : isDefault ? t("from.kopia") : t("from.other", { policy: policyName(from) });
  const elsewhere = resolved && !isHere && !isDefault ? from : null;
  const isGlobalOnly = !!field.global_only && e.target.includes(":");
  // Where zero means "not set", a value from above can be replaced here but not taken away.
  const isStuck = (field.kind === "plain" || field.kind === "list") && elsewhere !== null && !(Array.isArray(value) ? value.length : value) && !!(Array.isArray(effective) ? effective.length : effective);
  const lock = isGlobalOnly ? t("lock.globalOnly") : isStuck && elsewhere ? t(field.type === "flag" ? "lock.flag" : "lock.value", { policy: isInGlobal && from === GLOBAL ? t("global") : policyName(elsewhere) }) : undefined;
  const lines = field.type === "cron" && resolved?.cron.map((c) => <Note key={c.line} className={cn(c.error && "text-danger")}>{c.error ? `${c.line}: ${c.error}` : cronWords(c) || t("cron.custom")}</Note>);
  return (
    <FieldRow field={field} changed={changed} {...(lock && { lock })}
      control={<FieldInput field={field} value={value} disabled={isGlobalOnly} options={e.optionsOf(field)} onChange={(next) => e.setField(path, next)} below={lines} />}
      effect={(
        <>
          <p>{resolved ? shown(field, effective) : e.failed ? "" : t("loading")}</p>
          {resolved && (changed
            ? <Note className="flex items-center gap-1 text-warn">{t("was", { value: shown(field, valueAt(resolved.effective_before, path)) })}<Button look="quiet" className="h-5" onClick={() => e.setField(path, undefined)}>{t("undo")}</Button></Note>
            : <Note>{elsewhere ? <button type="button" className="tap text-left text-link underline" onClick={() => e.go(elsewhere)}>{origin}</button> : origin}</Note>)}
        </>
      )} />
  );
}

/** Settings that change, as they were and as they will be. */
export function FieldChanges({ repo, changes }: { repo: string; changes: readonly FieldChange[] }) {
  const { t } = useTranslation("policy");
  const { data: fields = [] } = useQuery({ ...fieldsQuery(repo), select: (m) => m.fields });
  const { shown } = useShown();
  const policyName = usePolicyName(repo);
  const origin = (from: string) => (from === "(global)" ? t("from.globalOrKopia") : t("from.other", { policy: policyName(from) }));
  return (
    <ul className="space-y-0.5 text-xs">
      {changes.map((c) => {
        const field = fields.find((f) => f.path === c.field) ?? { label: c.field, type: "int" as const, path: c.field };
        const side = (own: unknown, effective: unknown, from: string) => (own === null || own === undefined ? `${shown(field, effective)} (${origin(from)})` : `${shown(field, own)} (${t("from.here")})`);
        return (
          <li key={c.field} className="flex flex-wrap items-baseline gap-2">
            <span className="w-44 shrink-0">{field.label}</span><span className="text-danger line-through">{side(c.before, c.effective_before, c.from_before)}</span><span aria-hidden className="text-faint">→</span>
            <span className="font-medium text-ok">{side(c.after, c.effective_after, c.from_after)}</span>
          </li>
        );
      })}
    </ul>
  );
}
