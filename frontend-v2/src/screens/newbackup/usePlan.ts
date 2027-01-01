import { queryOptions, useQueries } from "@tanstack/react-query";
import { useState } from "react";
import { api } from "@/api/client";
import { repoKey } from "@/data/areas";
import { sourcesQuery } from "@/data/owners";
import { GLOBAL, resolvedQuery } from "@/data/policies";
import { useFitted, useTabQuery } from "@/data/tabQuery";
import { useNow } from "@/look/now";
import { type Choices, type Keep, useChoices, type When } from "./choices";
import { type Draft, type FolderFacts, inEffect, NO_CHANGES, useFolderFacts, useSystem } from "./facts";
import { rulesOf } from "./lists";
import { type Figures, figuresOf, nextTurn, scheduleFields, settled, startsAtOnce, type Write, writesFor } from "./plan";

/** What new rules in a policy leave out of each backup that follows it, in bytes. On many backups it takes the server seconds. */
const reachQuery = (repo: string, target: string, patterns: readonly string[]) => queryOptions({
  queryKey: repoKey("policies", repo, "reach", target, patterns),
  queryFn: async ({ signal }): Promise<Readonly<Record<string, number>>> => {
    const { breakdown, scope } = await api.post("/api/policies/price", { repo, target, patterns: [...patterns], limit: 0 }, { signal });
    const bytes = new Map(breakdown.map(({ source, results }) => [source, Object.values(results).reduce((sum, r) => sum + r.bytes, 0)]));
    return Object.fromEntries(scope.sources.map((source) => [source, bytes.get(source) ?? 0]));
  },
  staleTime: Infinity,
});

const hasSchedule = (draft: Draft | undefined): boolean => {
  const { intervalSeconds, timeOfDay, cron, manual } = inEffect(draft).scheduling ?? {};
  return !!manual || !!intervalSeconds || !!timeOfDay?.length || !!cron?.length;
};

/** Everything the parts of the page show, and what "Back up now" would do. */
export interface Plan {
  repo: string;
  choices: Choices;
  folders: readonly FolderFacts[];
  figures: Figures;
  /** Nothing was ever backed up here. */
  isFirst: boolean;
  when: When;
  keep: Keep;
  /** The first folder's policy as it is, or the Global one while there is none. */
  now: Draft | undefined;
  /** When the first backup by schedule starts; null when none does. */
  next: string | null;
  /** The folders that are new here would be backed up by themselves right after they were saved, not only then. */
  startsAtOnce: boolean;
  /** Seconds of an interval set above that a folder's own schedule can't stop. */
  leftover: number | null;
  writes: readonly Write[];
  /** The other backups that the new rules reach, and what those leave out there; more may turn up while it is looked into. */
  reach: { sources: readonly string[]; bytes: number; isLooking: boolean; /** There are others, and nothing can say what changes for them, such as before the first index. */ isUnknown: boolean };
  isKnown: boolean;
  /** Everything was looked at, so what the buttons do is what the page says. */
  isReady: boolean;
}

export function usePlan(repo: string): Plan {
  const fit = useFitted();
  const choices = useChoices();
  const system = useSystem();
  const { data: sources } = useTabQuery(sourcesQuery(repo));
  const { data: globalDraft } = useTabQuery(resolvedQuery(repo, GLOBAL, NO_CHANGES));
  const folders = useFolderFacts(repo, choices.folders, choices.rules);
  const figures = figuresOf(folders, system, choices);
  const isFirst = sources?.length === 0;
  const now = folders[0]?.draft ?? globalDraft;
  const { when, keep } = settled(choices, isFirst, hasSchedule(now));
  const writes = writesFor(folders, figures, system, choices, isFirst, { when, keep });

  const target = isFirst ? GLOBAL : folders[0]?.source ?? "";
  const fields = scheduleFields(when, choices, isFirst ? null : { inheritsCron: !!inEffect(now).scheduling?.cron?.length });
  const { data: after } = useTabQuery({ ...resolvedQuery(repo, target, { ...NO_CHANGES, fields }), enabled: when !== "follow" && target !== "" });
  const planned = when === "follow" ? now : after;
  const time = useNow(60_000);
  const isNew = folders.some((f) => !f.snapshots);
  const at = nextTurn(planned, isNew, time);

  // List by list, so that a tick asks about one list only; and one after another, to leave the server room.
  const asks = writes.flatMap((w) => figures.lists.flatMap((l) => {
    const patterns = l.on ? rulesOf(l.id, system).filter((r) => w.add.includes(r)) : [];
    return patterns.length ? [{ target: w.target, patterns }] : [];
  }));
  const [answered, setAnswered] = useState(0);
  const reaches = useQueries({ queries: asks.map((a, i) => fit({ ...reachQuery(repo, a.target, a.patterns), enabled: !figures.isMeasuring && i <= answered })) });
  const inARow = reaches.findIndex((r) => r.isPending);
  const next = inARow < 0 ? asks.length : inARow;
  if (next !== answered) setAnswered(next);
  const left = new Map<string, number>();
  for (const { data = {} } of reaches) for (const [source, bytes] of Object.entries(data)) if (!folders.some((f) => f.source === source)) left.set(source, (left.get(source) ?? 0) + bytes);
  const reach = {
    sources: [...left.keys()], bytes: [...left.values()].reduce((sum, b) => sum + b, 0), isLooking: inARow >= 0,
    isUnknown: reaches.some((r) => r.isError) && !!sources?.some((s) => !folders.some((f) => f.source === s)),
  };
  return {
    repo, choices, folders, figures, isFirst, when, keep, now, writes, reach,
    next: at, startsAtOnce: isNew && startsAtOnce(planned, at, time),
    leftover: !isFirst && (when === "day" || when === "week") ? inEffect(after).scheduling?.intervalSeconds || null : null,
    isKnown: !!sources && !!globalDraft,
    isReady: folders.length > 0 && !figures.isMeasuring && folders.every((f) => !f.problem && f.source !== "" && !!f.draft),
  };
}
