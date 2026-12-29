import type { UseQueryResult } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { openTab } from "@/address/view";
import { closeThing } from "@/address/panel";
import * as format from "@/format/format";
import { RuleDiff } from "@/panels/policy/RuleDiff";
import { savePrefs } from "@/state/prefs";
import { exactly } from "@/state/searchText";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { notifyFailure } from "@/ui/notice";
import { useClosePanel } from "@/ui/panel/Panel";
import { List, ListRow, Pill, Section } from "@/ui/panel/parts";
import { Callout, Check, Chips, Input, LateInput, Named, Note, Segments } from "@/ui/parts";
import { ProMark } from "@/ui/pro";
import { isSmart, type PolicyWrite, searchText, type Shape, type Target, type Where } from "./data";
import { isChild, usePolicyName } from "./names";
import type { ExcludeMany } from "./useExcludeMany";
import type { ExcludeOne } from "./useExcludeOne";

const PATTERN = "break-all font-mono text-(length:--fs-xs) text-muted";

/** The rules of each policy before and after, as kopia would keep them. */
export function Changes({ repo, writes, diffs, title }: { repo: string; writes: readonly PolicyWrite[]; diffs: readonly UseQueryResult<{ current_rules: string[]; resulting_rules: string[] }>[]; title: ReactNode }) {
  const { t } = useTranslation("exclude");
  const policyName = usePolicyName(repo);
  if (!writes.length) return null;
  return (
    <Section title={title} count={t("policies", { count: writes.length })}>
      <div className="space-y-2">
        {writes.map(({ target }, i) => {
          const { data, error } = diffs[i] ?? {};
          if (error) return <Callout key={target}>{policyName(target)}: {error.message}</Callout>;
          return data ? <RuleDiff key={target} label={policyName(target)} before={data.current_rules} after={data.resulting_rules} /> : <Note key={target}>{t("readingPolicy")}</Note>;
        })}
      </div>
    </Section>
  );
}

function LeavesOut({ working, amount, nothing, problem, onAgain }: { working: boolean; amount: string; nothing?: string; problem?: string; onAgain?: () => void }) {
  const { t } = useTranslation("exclude");
  return (
    <div className="rounded-md border border-bd bg-surface2 p-2 text-xs" data-testid="leaves-out" aria-live="polite">
      <div className="flex min-h-5.5 items-center gap-2">
        <span className="font-medium">{t("leavesOut")}</span>
        {working ? <span className="text-muted">{t("checkingIndex")}</span> : amount ? <span className="font-medium" data-field="amount">{amount}</span> : !problem && nothing && <span className="text-muted">{nothing}</span>}
        <span className="flex-1" />{onAgain && <Button look="quiet" className="h-5.5" disabled={working} onClick={onAgain}>{t("checkAgain")}</Button>}
      </div>
      {!working && problem && <Note className="mt-1">{problem}</Note>}
    </div>
  );
}

function RuleChoice({ e }: { e: ExcludeOne }) {
  const { t } = useTranslation("exclude");
  const { shape, levels, sep, thing, exclusion: { repo } } = e;
  const named = (id: Shape): { id: Shape; label: ReactNode } => ({ id, label: <>{t(`match.${id as "name"}`)}{isSmart(id) && <ProMark feature="exclude_smart" repo={repo} />}</> });
  const folderLabel = (at: (typeof levels)[number]) => { const name = at.name + (at.folder && !at.name.endsWith(sep) ? sep : ""); return at.root && at.level > 0 ? t("level.whole", { name }) : name; };
  const scope = (where: Where, level: number) => `${where}|${level}`;
  const places = isSmart(shape) ? [
    ...(shape !== "name" && !thing.folder && levels[1] ? [{ id: scope("here", 0), label: t("place.here", { folder: levels[1].name }) }] : []),
    ...levels.slice(1).map((at, i) => ({ id: scope("under", i + 1), label: t("place.under", { folder: at.name }) })),
    { id: scope("any", 0), label: t("place.any") },
  ] : [];
  const setScope = (id: string) => { const [where, level] = id.split("|"); e.setScope(where as Where, Number(level)); };
  return (
    <div className="space-y-2">
      <Named label={t("match.label")}>
        <Segments label={t("match.label")} data-testid="exclude-match" value={shape === "parent" ? "exact" : shape} onChoose={e.setShape}
          choices={[named("exact"), named("name"), ...(thing.folder ? [] : [named("extension")]), named("similar"), named("custom")]} />
        {e.wasPicked && <Note className="mt-1">{t("picked")}</Note>}
      </Named>
      {(shape === "exact" || shape === "parent") && levels.length > 1 && (
        <Named label={t("level.label")}><Chips label={t("level.label")} value={String(e.level)} onChoose={(level) => e.setScope("any", Number(level))} choices={levels.toReversed().map((at) => ({ id: String(at.level), label: folderLabel(at) }))} /></Named>
      )}
      {places.length > 0 && <Named label={t("place.label")}><Chips label={t("place.label")} value={scope(e.where, e.where === "here" ? 0 : e.level)} onChoose={setScope} choices={places} /></Named>}
      {shape === "similar" && (
        <div><LateInput value={e.leaf} onCommit={(leaf) => e.setLeaf(leaf.trim())} wait={400} aria-label={t("match.similar")} placeholder={t("similar.hint")} spellCheck={false} className="font-mono text-xs" /><Note className="mt-1">{t("similar.note")}</Note></div>
      )}
      {e.isCustom && (
        <div><LateInput value={e.custom} onCommit={e.setCustom} onEnter={e.goOn} wait={400} aria-label={t("match.custom")} data-testid="exclude-custom" placeholder={t("custom.hint")} spellCheck={false} className="font-mono text-xs" /><Note className="mt-1">{t("custom.note")}</Note></div>
      )}
    </div>
  );
}

/** One policy the rule can go to. */
function PolicyChoice({ e, target: x }: { e: ExcludeOne; target: Target }) {
  const { t } = useTranslation("exclude");
  const policyName = usePolicyName(e.exclusion.repo);
  const patterns = e.patternsOf(x);
  const isOn = e.ticked.has(x.target) && patterns.length > 0;
  const rules = (count: number) => t("rules", { count });
  const why = (): string => {
    const used = x.uses_count ? t("policy.used", { count: x.uses_count }) : t("policy.unused");
    switch (x.role) {
      case "start": return t("policy.start");
      case "folder": return t("policy.folder", { rules: rules(x.existing_rule_count) });
      case "child": return t("policy.child", { from: policyName(x.inherits_from ?? "global") });
      default: return `${x.existing_rule_count ? rules(x.existing_rule_count) : t("policy.none")} · ${used}`;
    }
  };
  const isOut = !e.isCustom && patterns.length > 0 && x.covers.length > 0 && x.covers.every((c) => c.already_excluded);
  const from = policyName(x.inherits_from ?? "global");
  const inherited = rules(x.inherited_rules.length);
  return (
    <li className={cn("relative rounded-md border px-2 py-1.5 transition-colors", isOn ? "border-fg bg-sel" : "border-bd-soft", !patterns.length && "opacity-50")}>
      {/* Its label reaches over the whole card, so a click anywhere on it counts. */}
      <label translate="no" className={cn("flex items-center gap-2 text-xs font-medium break-all after:absolute after:inset-0", patterns.length > 0 && "cursor-pointer")}>
        <input type="checkbox" autoComplete="off" checked={isOn} disabled={!patterns.length} onChange={() => e.toggle(x)} />
        {policyName(x.target)}{x.smart && !e.isCustom && <Pill tone="ok">{t("policy.pick")}</Pill>}{isOut && <Pill>{t("alreadyOut")}</Pill>}
      </label>
      <div className="ml-5.5">
        <Note>{why()}</Note>
        {patterns.map((pattern) => {
          const roots = e.isCustom ? undefined : x.pattern_roots.find((r) => r.pattern === pattern)?.roots;
          return <p key={pattern} className={PATTERN}><span translate="no">{pattern}</span>{roots && <span className="font-sans"> {t("policy.for", { roots: roots.join(", ") })}</span>}</p>;
        })}
      </div>
      {isChild(x) && isOn && (
        <div className="relative z-1 mt-1.5 ml-6 space-y-1 border-t border-dashed border-bd pt-1.5">
          <Check checked={e.copies(x)} onChange={() => e.toggleCopies(x)} className="cursor-pointer font-medium">{t("policy.keep", { rules: inherited, from })}</Check>
          <Note className="ml-5.5">{t("policy.keepNote")}</Note>
          {!e.copies(x) && <Callout>{e.lost(x)}</Callout>}
        </div>
      )}
    </li>
  );
}

function Matches({ e }: { e: ExcludeOne }) {
  const { t } = useTranslation("exclude");
  const close = useClosePanel();
  const [filter, setFilter] = useState("");
  const { first, plan: [rule], exclusion: { repo }, thing } = e;
  if (!first?.examples.length || e.pricing) return null;
  const wanted = filter.trim().toLowerCase();
  const rows = wanted ? first.examples.filter((m) => m.path.toLowerCase().includes(wanted)) : first.examples;
  const openSearch = () => {
    savePrefs({ search_kind: "files" }).catch(notifyFailure);
    close();
    closeThing();
    openTab(repo, "search", { q: exactly(searchText(rule?.patterns[0] ?? "", thing.path)) });
  };
  return (
    <Named label={t("matched")}>
      <Input value={filter} onChange={(ev) => setFilter(ev.target.value)} placeholder={t("filter")} aria-label={t("filter")} className="mb-1 h-(--ctl-h) text-xs" />
      <List className="max-h-65">
        {rows.map((m) => <ListRow key={m.path} className="[content-visibility:auto]"><span translate="no" className="min-w-0 flex-1 font-mono break-all">{m.path}</span><span className="shrink-0 text-muted tabular-nums">{format.size(m.size)}</span></ListRow>)}
      </List>
      {first.examples.length < first.matches && <Note className="mt-1">{t("shown", { shown: format.count(first.examples.length), total: format.count(first.matches) })} · <button type="button" className="text-link underline" onClick={openSearch}>{t("openInSearch")}</button></Note>}
    </Named>
  );
}

/** One file or folder: the rule, where it goes, what it leaves out, and what changes. */
export function OneBody({ e }: { e: ExcludeOne }) {
  const { t } = useTranslation("exclude");
  return (
    <div className="space-y-4 p-4">
      <RuleChoice e={e} />
      <div>
        <div className="mb-1 flex items-center gap-2">
          <h3 className="text-xs font-medium">{t("goes")}</h3><span className="flex-1" />
          <Segments label={t("goes")} data-testid="exclude-reach" value={e.reach} onChoose={e.setReach} choices={[{ id: "smart", label: t("reach.smart") }, { id: "manual", label: t("reach.manual") }]} />
        </div>
        {e.error ? <Callout role="alert">{e.error.message}</Callout> : !e.found ? <Note>{t("reading")}</Note> : !e.targets.length && <Note>{t("nowhere")}</Note>}
        <ul className={cn("space-y-1", e.waiting && "kl-waiting")}>{e.targets.map((x) => <PolicyChoice key={x.target} e={e} target={x} />)}</ul>
        {e.coverage && <p className="mt-2 text-(length:--fs-xs) font-medium" data-field="coverage">{e.coverage}</p>}
      </div>
      <LeavesOut working={e.pricing || e.waiting} amount={e.amount} nothing={e.nothing} problem={e.problem} onAgain={e.again} />
      <Matches e={e} />
      <Changes repo={e.exclusion.repo} writes={e.writes} diffs={e.diffs} title={t("changes")} />
    </div>
  );
}

/** Several things at once. */
export function ManyBody({ e }: { e: ExcludeMany }) {
  const { t } = useTranslation("exclude");
  const { repo } = e.exclusion;
  const policyName = usePolicyName(repo);
  const smart = <ProMark feature="exclude_smart" repo={repo} />;
  return (
    <div className="space-y-4 p-4">
      <div className="space-y-2">
        <Named label={t("match.label")}>
          <Segments label={t("match.label")} data-testid="exclude-match" value={e.shape} onChoose={e.setShape} choices={[
            { id: "exact", label: t("match.exact"), tip: t("many.exactTip") }, { id: "parent", label: t("match.parent") }, { id: "name", label: <>{t("match.name")}{smart}</> },
            { id: "extension", label: <>{t("match.extension")}{smart}</>, tip: t("many.extensionTip") }, { id: "similar", label: <>{t("match.similar")}{smart}</> },
          ]} />
        </Named>
        {isSmart(e.shape) && (
          <Named label={t("place.label")}>
            <Segments label={t("place.label")} value={e.where} onChoose={e.setWhere} choices={[...(e.shape === "name" ? [] : [{ id: "here" as const, label: t("many.here") }]), { id: "under", label: t("many.under") }, { id: "any", label: t("place.any") }]} />
          </Named>
        )}
      </div>
      <Section title={t("fact.items")} count={t("many.on", { on: e.on.length, count: e.items.length })}>
        <ul className="space-y-1">
          {e.items.map((it) => (
            <li key={`${it.thing.source}|${it.thing.path}`} className={cn("rounded-md border px-2 py-1.5 [content-visibility:auto]", it.on ? "border-fg bg-sel" : "border-bd-soft")}>
              <Check checked={it.on} disabled={!it.found} onChange={it.toggle} className="items-start [&>input]:mt-0.5">
                <span className="min-w-0 flex-1">
                  <span translate="no" className="block font-mono break-all">{it.thing.path}</span><Note className={cn(it.error && "text-danger")}>{it.status}</Note>
                  {it.targets.map((x) => <span key={x.target} translate="no" className={cn("block", PATTERN)}>{x.patterns.join(",  ")}  →  {policyName(x.target)}</span>)}
                </span>
              </Check>
            </li>
          ))}
        </ul>
      </Section>
      <LeavesOut working={e.pricing} amount={e.amount} nothing={e.exclusion.already ? t("why.nothing") : t("why.pick")} />
      {e.coverage && <p className="text-(length:--fs-xs) font-medium" data-field="coverage">{e.coverage}</p>}
      <Changes repo={repo} writes={e.writes} diffs={e.diffs} title={t("changes")} />
    </div>
  );
}
