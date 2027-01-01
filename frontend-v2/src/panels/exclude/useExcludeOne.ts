import { useQueries, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { usePermissions } from "@/data/permissions";
import * as format from "@/format/format";
import { nameOf } from "@/format/paths";
import { diffQuery, EXACT, inWriteOrder, priceQuery, type Rule, type Shape, stillBackedUp, type Target, targetsQuery, type Thing, type Where } from "./data";
import type { Exclusion } from "./exclusion";
import { isChild, usePolicyName } from "./names";

const NAMED = 3;

/** Excluding one file or folder: the rule, the policies it goes to, and what it leaves out. */
export function useExcludeOne(repo: string, thing: Thing, opened: number, given?: Rule) {
  const { t } = useTranslation(["exclude", "files"]);
  const policyName = usePolicyName(repo);
  const smartIsOn = !usePermissions(repo).lockedFeatures.has("exclude_smart");
  // Until the user picks one, the server may pick a rule that reaches every backup.
  const [chosen, setChosen] = useState<Rule | null>(given ?? null);
  const [custom, setCustom] = useState("");
  const [goesOn, setGoesOn] = useState(false);
  const [byHand, setByHand] = useState<ReadonlySet<string> | null>(null);
  const [dropped, setDropped] = useState<ReadonlySet<string>>(new Set());

  const rule = chosen ?? EXACT;
  const query = useQuery(targetsQuery(repo, thing, rule, !chosen && smartIsOn, opened));
  const found = query.data;
  const settled = !!found && !query.isPlaceholderData && !query.error;
  const shape: Shape = chosen?.shape ?? (found?.shape as Shape | undefined) ?? "exact";
  const isCustom = shape === "custom";
  const targets = found?.targets ?? [];
  const typed = custom.trim();
  const patternsOf = (target: Target): string[] => (isCustom ? typed ? [typed] : [] : target.patterns.length ? target.patterns : target.pattern ? [target.pattern] : []);

  // Text typed by hand has no coverage of its own, so it goes where these backups get their rules.
  const suggested = targets.filter((x) => (isCustom ? x.role === "owner" || x.role === "start" : x.smart) && patternsOf(x).length).map((x) => x.target);
  const ticked = byHand ?? new Set(suggested);
  const picked = targets.filter((x) => ticked.has(x.target) && patternsOf(x).length);
  const copies = (x: Target) => isChild(x) && !dropped.has(x.target);
  const plan = inWriteOrder(picked.map((x) => {
    const patterns = patternsOf(x);
    return { target: x.target, patterns, of: x, add: copies(x) ? [...x.inherited_rules.filter((r) => r !== patterns[0]), ...patterns] : patterns };
  }));
  const writes = plan.map(({ target, add }) => ({ target, add }));

  const prices = useQueries({ queries: plan.map((w) => ({ ...priceQuery(repo, w.target, w.patterns, true), enabled: settled })) });
  const diffs = useQueries({ queries: writes.map((w) => ({ ...diffQuery(repo, w), enabled: settled })) });
  const pricing = settled && prices.some((p) => p.isFetching);
  const priced = prices.flatMap((p) => p.data ?? []);
  const first = prices[0]?.data;

  const { sources = [] } = found ?? {};
  const still = found && !isCustom ? stillBackedUp(found, picked) : [];
  const already = settled && !isCustom && sources.length > 0 && sources.every((s) => s.already_excluded);
  const coverage = (): string => {
    if (isCustom || !settled || !sources.length) return "";
    if (already) return t("coverage.already");
    if (!still.length) return t(sources.length === 1 ? "coverage.one" : sources.length === 2 ? "coverage.both" : "coverage.all", { all: sources.length });
    const names = still.slice(0, NAMED).map((s) => s.root || s.source).join(", ") + (still.length > NAMED ? ` ${t("coverage.more", { count: still.length - NAMED })}` : "");
    return t("coverage.some", { some: sources.length - still.length, count: sources.length, names });
  };
  /** Several policies can reach the same files: each counts once when all of them are known, else this is the most it can be. */
  const leavesOut = (): string => {
    if (pricing || !priced.length || priced.length < prices.length || priced.some((p) => p.error)) return "";
    const isWhole = priced.every((p) => p.isWhole);
    const once = new Map(priced.flatMap((p) => p.examples.map((e) => [e.path, e.size] as const)));
    const files = isWhole ? once.size : priced.reduce((sum, p) => sum + p.files, 0);
    const bytes = isWhole ? [...once.values()].reduce((sum, b) => sum + b, 0) : priced.reduce((sum, p) => sum + p.bytes, 0);
    const amount = `${t("files:count", { count: files, shown: format.count(files) })} · ${format.size(bytes)}`;
    return isWhole ? amount : t("upTo", { amount });
  };
  const problem = (): string => {
    const failed = prices.findIndex((p) => p.error || p.data?.error);
    const why = failed < 0 ? "" : prices[failed]?.data?.error ?? prices[failed]?.error?.message ?? "";
    if (isCustom) return !first ? why : first.error ? t("custom.bad", { reason: first.error }) : first.negated ? t("custom.negated") : first.files === 0 ? t("custom.nothing") : "";
    return why && t("cantCheck", { policy: policyName(plan[failed]?.target ?? ""), reason: why });
  };
  const nothing = plan.length ? "" : isCustom ? t("why.write") : already ? t("why.nothing") : t("why.pick");
  const amount = leavesOut();
  const drops = plan.filter((w) => isChild(w.of) && !copies(w.of));
  const rules = (count: number): string => t("rules", { count });
  const lost = (x: Target) => t("drops", { policy: policyName(x.target), rules: rules(x.inherited_rules.length), from: policyName(x.inherits_from ?? "global") });
  const written = (w: (typeof plan)[number]): string => {
    if (!isChild(w.of)) return w.patterns.join(",  ");
    return t(copies(w.of) ? "fact.copies" : "fact.stops", { rule: w.patterns[0] ?? "", rules: rules(w.of.inherited_rules.length), from: policyName(w.of.inherits_from ?? "global") });
  };

  const change = (part: Partial<Rule>) => setChosen({ ...rule, shape, level: 0, where: "any", ...part });
  const exclusion: Exclusion = {
    repo, writes, already, still: still.map((s) => s.source), shape, label: nameOf(thing.path), edited: chosen !== (given ?? null) || byHand !== null,
    items: [{ ...thing, source: thing.source ?? sources[0]?.source ?? null }],
    loading: query.isFetching, checking: query.isFetching || pricing, goesOn, wentOn: () => setGoesOn(false),
    ready: settled && plan.length > 0 && !pricing && prices.every((p) => p.data && !p.data.error),
    question: () => {
      const count = plan.reduce((sum, w) => sum + w.patterns.length, 0);
      const [only, ...others] = plan;
      return {
        title: t("ask", { count }), confirm: t("add", { count }), note: t("askNote"), danger: drops.length > 0, ...(drops.length > 0 && { callout: drops.map((w) => lost(w.of)).join(" ") }),
        facts: [
          ...(only && !others.length ? [[t("fact.rule", { count: only.patterns.length }), written(only)] as const, [t("fact.addedTo"), policyName(only.target)] as const] : plan.map((w) => [policyName(w.target), written(w)] as const)),
          ...(amount ? [[t("leavesOut"), amount] as const] : []), ...(coverage() ? [[t("fact.result"), coverage()] as const] : []),
        ],
      };
    },
  };
  return {
    exclusion, thing, shape, isCustom, custom, setCustom, goOn: () => setGoesOn(true), targets, ticked, plan, found, settled, waiting: query.isPlaceholderData, error: query.error,
    level: rule.level, where: rule.where, leaf: chosen?.leaf || found?.similar_default || "", levels: found?.levels ?? [], sep: found?.sep ?? "/",
    wasPicked: !chosen && !!found?.picked, reach: byHand ? "manual" as const : "smart" as const,
    setShape: (next: Shape) => { if (next !== shape) change({ shape: next, leaf: "" }); },
    setScope: (where: Where, level: number) => change({ where, level, leaf: rule.leaf }),
    setLeaf: (leaf: string) => change({ where: rule.where, level: rule.level, leaf }),
    setReach: (next: "smart" | "manual") => setByHand(next === "smart" ? null : new Set(ticked)),
    toggle: (x: Target) => {
      if (!patternsOf(x).length) return;
      const next = new Set(ticked);
      if (!next.delete(x.target)) next.add(x.target);
      setByHand(next);
    },
    copies, toggleCopies: (x: Target) => setDropped((d) => { const next = new Set(d); if (!next.delete(x.target)) next.add(x.target); return next; }),
    patternsOf, lost, coverage: coverage(), amount, pricing, problem: problem(), nothing, first, prices, diffs, writes,
    again: () => { for (const p of prices) void p.refetch(); },
  };
}
export type ExcludeOne = ReturnType<typeof useExcludeOne>;
