import { useState } from "react";
import { useTranslation } from "react-i18next";
import { fieldsQuery, severalQuery, targetOf } from "@/data/policies";
import { useWhyOff } from "@/data/permissions";
import { isRetention } from "@/data/retention";
import { useTabQuery } from "@/data/tabQuery";
import { useSettled } from "@/look/settled";
import { usePolicyName } from "@/panels/exclude/names";
import { SECTIONS } from "@/panels/policy/drafts";
import { Effect } from "@/panels/policy/Effect";
import { FieldInput } from "@/panels/policy/FieldInput";
import { FieldRow, FieldTable } from "@/panels/policy/FieldRows";
import { type Field, useShown } from "@/panels/policy/values";
import { startJob } from "@/panels/job/job";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { Pill } from "@/ui/panel/parts";
import { Callout, Note } from "@/ui/parts";

type Values = Readonly<Record<string, unknown>>;
const ENOUGH = 2;

/** The same settings for several policies: what to set, and for each of them where it gets written. */
export function Several({ repo, picked, start, onDone }: { repo: string; picked: readonly string[]; /** What another screen has filled in: it is meant for every policy that was picked there. */ start?: Values | undefined; onDone: () => void }) {
  const { t } = useTranslation("policy");
  const policyName = usePolicyName(repo);
  const { shown } = useShown();
  const off = useWhyOff(repo, "non_destructive");
  const { data: meta } = useTabQuery(fieldsQuery(repo));
  const [values, setValues] = useState<Values>(start ?? {});
  // Ticks the user changed; the others follow from the plan.
  const [ticks, setTicks] = useState<Readonly<Record<string, boolean>>>({});
  const settled = useSettled(JSON.stringify([picked, values]), 300);
  const [targets, fields] = JSON.parse(settled) as [string[], Values];
  const isAsking = targets.length >= ENOUGH && Object.keys(fields).length > 0;
  const { data, error } = useTabQuery({ ...severalQuery(repo, targets, fields), enabled: isAsking });
  const plans = isAsking && Object.keys(values).length ? data?.filter((p) => p.field in values) ?? [] : [];
  const fieldOf = (path: string): Field | undefined => meta?.fields.find((f) => f.path === path);
  const say = (path: string, value: unknown): string => { const field = fieldOf(path); return field ? shown(field, value) : String(value); };

  const set = (path: string, value: unknown) => setValues((all) => { const { [path]: _before, ...others } = all; const next = value === "" || (Array.isArray(value) && !value.length) ? null : value; return next === undefined ? others : { ...others, [path]: next }; });
  const key = (path: string, target: string) => `${path}|${target}`;
  const isTicked = (path: string, row: { target: string; inherits: boolean }) => ticks[key(path, row.target)] ?? (row.inherits || (!!start && path in start));
  const above = (path: string, parent: string) => key(path, `above:${parent}`);
  const today = (path: string): string => {
    const plan = plans.find((p) => p.field === path);
    if (!plan) return t(picked.length < ENOUGH ? "several.pick" : "several.across");
    const all = new Set(plan.rows.map((r) => JSON.stringify(r.effective ?? null)));
    return all.size === 1 ? say(path, plan.rows[0]?.effective) : t("several.mixed");
  };
  const byPolicy = new Map<string, Record<string, unknown>>();
  const write = (target: string, path: string, value: unknown) => byPolicy.set(target, { ...byPolicy.get(target), [path]: value });
  for (const plan of plans) {
    for (const row of plan.rows) if (isTicked(plan.field, row)) write(targetOf(row.target), plan.field, plan.value);
    if (plan.common_parent && ticks[above(plan.field, plan.common_parent)]) write(targetOf(plan.common_parent), plan.field, plan.value);
  }
  const writes = [...byPolicy].map(([target, changed]) => ({ target, fields: changed }));
  const kept = writes.flatMap(({ target, fields: all }) => { const some = Object.entries(all).filter(([path]) => isRetention(path)); return some.length ? [{ target, fields: Object.fromEntries(some) }] : []; });

  const save = async () => {
    const count = writes.reduce((sum, w) => sum + Object.keys(w.fields).length, 0);
    const yes = await ask({
      title: t("several.ask", { count: writes.length }), facts: writes.slice(0, 8).map((w) => [policyName(w.target), Object.entries(w.fields).map(([path, value]) => `${fieldOf(path)?.label ?? path}: ${value === null ? t("inherit") : say(path, value)}`).join("; ")] as const),
      note: t("several.note", { count }), confirm: t("several.save", { count: writes.length }),
    });
    if (yes && await startJob("policy_write", repo, { writes }, t("policies", { count: writes.length }))) onDone();
  };

  return (
    <div className="space-y-3">
      <div className="rounded-md border border-bd bg-surface p-3">
        <div className="flex flex-wrap items-center gap-2"><p className="flex-1 font-medium">{picked.length < ENOUGH ? t("several.pickMore") : t("several.editing", { count: picked.length })}</p><Button onClick={onDone}>{t("several.done")}</Button></div>
        <Note className="mt-1">{t("several.only")}</Note>
      </div>
      {picked.length >= ENOUGH && SECTIONS.filter((s) => s !== "exclusions").map((section) => {
        const own = meta?.fields.filter((f) => f.section === section && f.kind !== "local") ?? [];
        const changed = own.filter((f) => f.path in values).length;
        return (
          <details key={section} open={section === "retention"} className="rounded-md border border-bd bg-surface p-3">
            <summary className="cursor-pointer text-sm font-medium select-none">{t(`section.${section}`)} {changed > 0 && <Pill tone="warn">{t("several.changed", { count: changed })}</Pill>}</summary>
            <div className="mt-2">
              <FieldTable several>
                {own.map((field) => (
                  <FieldRow key={field.path} field={field} changed={field.path in values}
                    control={<FieldInput field={field} value={values[field.path]} onChange={(value) => set(field.path, value)} disabled={false} options={(field.options === "compressors" ? meta?.compressors : field.options === "splitters" ? meta?.splitters : undefined) ?? []} />}
                    effect={<><p>{today(field.path)}</p><Note className="flex items-center gap-1">{t("several.acrossNote")}{field.path in values && <Button look="quiet" className="h-5" onClick={() => set(field.path, undefined)}>{t("undo")}</Button>}</Note></>} />
                ))}
              </FieldTable>
            </div>
          </details>
        );
      })}
      {error && <Callout role="alert">{error.message}</Callout>}
      {plans.map((plan) => {
        const parent = plan.common_parent;
        const label = fieldOf(plan.field)?.label ?? plan.field;
        const takeParent = (on: boolean) => setTicks((all) => ({ ...all, ...(on && Object.fromEntries(plan.rows.map((r) => [key(plan.field, r.target), false]))), ...(parent && { [above(plan.field, parent)]: on }) }));
        const line = "flex items-center gap-2 border-t border-bd-soft px-1.5 py-1.5 text-xs touch:min-h-11";
        return (
          <section key={plan.field} className="space-y-2 rounded-md border border-bd bg-surface p-3" data-testid="several-plan">
            <h3 className="text-sm font-medium">{t("several.where", { setting: label, value: plan.value === null ? t("inherit") : say(plan.field, plan.value) })}</h3>
            {parent && <Callout className="flex flex-wrap items-center gap-2"><span className="flex-1">{t("several.common", { policy: policyName(targetOf(parent)) })}</span><Button look="quiet" onClick={() => takeParent(true)}>{t("several.useCommon", { policy: policyName(targetOf(parent)) })}</Button></Callout>}
            <div>
              {parent && ticks[above(plan.field, parent)] && <label className={line}><input type="checkbox" checked onChange={() => takeParent(false)} /><span translate="no" className="min-w-0 flex-1 font-mono break-all">{policyName(targetOf(parent))}</span><span className="text-muted">{t("several.parent")}</span></label>}
              {plan.rows.map((row) => (
                <label key={row.target} className={cn(line, "cursor-pointer phone:flex-wrap")}>
                  <input type="checkbox" checked={isTicked(plan.field, row)} onChange={() => setTicks((all) => ({ ...all, [key(plan.field, row.target)]: !isTicked(plan.field, row) }))} /><span translate="no" className="min-w-0 flex-1 font-mono break-all">{policyName(targetOf(row.target))}</span>
                  <span>{say(plan.field, row.effective)} · {row.inherits ? t("from.other", { policy: policyName(targetOf(row.from)) }) : t("from.here")}</span>
                  {row.creates_policy && <Pill>{t("several.creates")}</Pill>}{row.no_effect && <Pill tone="warn" tip={t("several.noEffectTip")}>{t("several.noEffect")}</Pill>}{!row.inherits && <Pill>{t("several.ownValue")}</Pill>}
                </label>
              ))}
            </div>
          </section>
        );
      })}
      {plans.length > 0 && kept.length > 0 && <section className="space-y-2 rounded-md border border-bd bg-surface p-3"><h3 className="text-sm font-medium">{t("impact.title")}</h3><Effect repo={repo} writes={kept} /><Note>{t("impact.note")}</Note></section>}
      {plans.length > 0 && <div className="flex items-center gap-2"><Note className="flex-1">{off ?? t("several.oneJob")}</Note><Button look="primary" data-testid="several-save" disabled={!writes.length || off !== null} onClick={() => void save()}>{t("several.save", { count: writes.length })}…</Button></div>}
    </div>
  );
}
