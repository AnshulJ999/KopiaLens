import { useQueries, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { usePermissions } from "@/data/permissions";
import * as format from "@/format/format";
import { diffQuery, inWriteOrder, manyTargetsQuery, priceQuery, type Shape, stillBackedUp, type Thing, type Where } from "./data";
import type { Exclusion } from "./exclusion";
import { usePolicyName } from "./names";

/** Excluding several things: each goes where its own backups get their rules, and the rules are written together. */
export function useExcludeMany(repo: string, things: readonly Thing[], opened: number) {
  const { t } = useTranslation(["exclude", "files"]);
  const policyName = usePolicyName(repo);
  const smartIsOn = !usePermissions(repo).lockedFeatures.has("exclude_smart");
  const [shape, setShape] = useState<Shape>("exact");
  const [where, setWhere] = useState<Where>("any");
  const [off, setOff] = useState<ReadonlySet<number>>(new Set());
  const query = useQuery(manyTargetsQuery(repo, things, shape, where, shape === "exact" && smartIsOn, opened));
  const loading = query.isFetching;

  const items = things.map((thing, i) => {
    const answer = query.data?.[i];
    const found = answer && "found" in answer ? answer.found : undefined;
    const error = answer && "error" in answer ? answer.error : "";
    const targets = found?.targets.filter((x) => x.smart && x.patterns.length) ?? [];
    const sources = found?.sources ?? [];
    const still = found ? stillBackedUp(found, targets) : [];
    const status = (): string => {
      if (error) return error;
      if (!found) return t("many.reading");
      if (!sources.length) return t("many.nowhere");
      if (!targets.length) return t(still.length ? "many.noPick" : "many.already");
      return still.length ? t("many.some", { some: sources.length - still.length, count: sources.length }) : t("many.all", { count: sources.length });
    };
    return { thing, found, error, targets, sources, still, status: status(), on: !error && !off.has(i), toggle: () => setOff((o) => { const next = new Set(o); if (!next.delete(i)) next.add(i); return next; }) };
  });
  const on = items.filter((i) => i.on);

  const byPolicy = new Map<string, Set<string>>();
  for (const target of on.flatMap((i) => i.targets)) byPolicy.set(target.target, new Set([...byPolicy.get(target.target) ?? [], ...target.patterns]));
  const writes = inWriteOrder([...byPolicy].map(([target, add]) => ({ target, add: [...add] })));
  const settled = !loading && !!query.data;
  const prices = useQueries({ queries: writes.map((w) => ({ ...priceQuery(repo, w.target, w.add, false), enabled: settled })) });
  const diffs = useQueries({ queries: writes.map((w) => ({ ...diffQuery(repo, w), enabled: settled })) });
  const pricing = loading || prices.some((p) => p.isFetching);
  const files = prices.reduce((sum, p) => sum + (p.data?.files ?? 0), 0);
  const bytes = prices.reduce((sum, p) => sum + (p.data?.bytes ?? 0), 0);
  const amount = settled && writes.length ? t("upTo", { amount: `${t("files:count", { count: files, shown: format.count(files) })} · ${format.size(bytes)}` }) : "";
  const coverage = settled ? t("many.coverage", { done: on.filter((i) => i.found && !i.still.length).length, count: on.length }) : "";

  const exclusion: Exclusion = {
    repo, writes, shape, loading, label: t("items", { count: on.length }), edited: shape !== "exact" || off.size > 0, checking: loading || pricing, goesOn: false, wentOn: () => undefined,
    items: on.map((i) => ({ ...i.thing, source: i.thing.source ?? i.sources[0]?.source ?? null })),
    ready: settled && !pricing && writes.length > 0 && prices.every((p) => p.data && !p.data.error),
    already: settled && on.length > 0 && on.every((i) => i.sources.length > 0 && !i.targets.length && !i.still.length),
    still: [...new Set(on.flatMap((i) => i.still.map((s) => s.source)))],
    question: () => {
      const count = writes.reduce((sum, w) => sum + w.add.length, 0);
      return {
        title: t("ask", { count }), confirm: t("add", { count }), note: t("askNote"),
        facts: [
          ...writes.map((w) => [policyName(w.target), w.add.length === 1 ? w.add[0] ?? "" : t("rules", { count: w.add.length })] as const),
          [t("fact.items"), t("many.on", { on: on.length, count: items.length })], [t("leavesOut"), amount], [t("fact.result"), coverage],
        ],
      };
    },
  };
  return { exclusion, items, on, shape, where, setWhere, setShape: (next: Shape) => { setShape(next); setWhere("any"); }, writes, diffs, pricing, amount, coverage };
}
export type ExcludeMany = ReturnType<typeof useExcludeMany>;
