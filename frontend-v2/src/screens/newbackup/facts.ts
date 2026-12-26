import { queryOptions, useQueries } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { appKey } from "@/data/areas";
import { queryClient } from "@/data/client";
import { hostQuery } from "@/data/host";
import { newSnapshotQuery, type PolicySummary } from "@/data/newSnapshot";
import { folderOf, ownerOf, sourcesQuery } from "@/data/owners";
import { type PolicyChanges, resolvedQuery, targetOf } from "@/data/policies";
import { useFitted, useTabQuery } from "@/data/tabQuery";
import { rulesQuery } from "@/panels/thing/data";
import { isInside } from "./choices";
import { NOW, type System } from "./lists";
import { offeredLists } from "./plan";

export type Places = Answer<"/api/newsnap/places", "get">;
export type Measure = Answer<"/api/newsnap/measure", "post">;
export type Draft = Answer<"/api/policies/resolve", "post">;
/** What the page reads of a policy, as kopia stores it. */
interface PolicyParts {
  files?: { ignore?: string[] };
  scheduling?: { intervalSeconds?: number; timeOfDay?: { hour?: number; min?: number }[]; cron?: string[]; manual?: boolean; runMissed?: boolean };
  retention?: Record<string, unknown>;
}
/** The settings that hold for a folder, whichever policy they come from. */
export const inEffect = (draft: Draft | undefined): PolicyParts => (draft?.effective ?? {}) as PolicyParts;
export const NO_CHANGES: PolicyChanges = { add: [], remove: [], delete_policy: false, fields: {}, order: null };

export const placesQuery = (repo: string) => queryOptions({
  queryKey: appKey("backup-places", repo),
  queryFn: ({ signal }) => api.get("/api/newsnap/places", { query: { repo }, signal }),
  staleTime: Infinity,
});

interface RuleList { id: string; rules: readonly string[] }
/** How big a folder is and what each list of rules leaves out of it. Looking takes some seconds on a big one. */
const measureQuery = (repo: string, path: string, lists: readonly RuleList[]) => queryOptions({
  queryKey: appKey("measure", path, lists, repo),
  queryFn: ({ signal }) => api.post("/api/newsnap/measure", { path, lists: lists.map(({ id, rules }) => ({ id, rules: [...rules] })) }, { query: { repo }, signal }),
  staleTime: Infinity,
  // With one more rule, the figures for the others stay until it is measured as well.
  placeholderData: (before, query) => (query?.queryKey[2] === path ? before : undefined),
});

/** Reads the disk anew, for folders that changed since. */
export const lookAgain = (): Promise<void> => queryClient.invalidateQueries({ queryKey: appKey("measure") });

/** One folder that is to be backed up, and what is known about it. */
export interface FolderFacts {
  path: string;
  /** How kopia will call it; empty until known. */
  source: string;
  problem: string | null;
  /** How many snapshots of it there are here. */
  snapshots: number;
  /** A backup of this computer that has it already, as part of a bigger folder. */
  within: string | null;
  size: number | null;
  files: number | null;
  /** The policy it follows, and the one its rules come from. */
  policy: PolicySummary | undefined;
  rulesFrom: string;
  /** The rules in effect for it. */
  rules: readonly string[];
  draft: Draft | undefined;
  measure: Measure | undefined;
  /** Why nothing could be measured. The folder can be backed up all the same. */
  unseen: string | null;
  isMeasuring: boolean;
}

export const useSystem = (): System => useTabQuery({ ...hostQuery, select: (h) => h.os as System }).data ?? "windows";

export function useFolderFacts(repo: string, paths: readonly string[], ownRules: readonly string[]): FolderFacts[] {
  const fit = useFitted();
  const system = useSystem();
  const { data: sources = [] } = useTabQuery(sourcesQuery(repo));
  const checks = useQueries({ queries: paths.map((path) => fit(newSnapshotQuery(repo, path))) });
  const sizes = useQueries({ queries: paths.map((path) => fit(measureQuery(repo, path, []))) });
  const sourceAt = (i: number): string => { const check = checks[i]?.data; return check?.ok ? check.source : ""; };
  const drafts = useQueries({ queries: paths.map((_, i) => fit({ ...resolvedQuery(repo, sourceAt(i), NO_CHANGES), enabled: sourceAt(i) !== "" })) });
  const lists = offeredLists(system, paths, ownRules);
  const measures = useQueries({
    queries: paths.map((path, i) => {
      const now = inEffect(drafts[i]?.data).files?.ignore ?? [];
      return fit({ ...measureQuery(repo, path, [{ id: NOW, rules: now }, ...lists]), enabled: !!drafts[i]?.data });
    }),
  });
  /** The backup of this computer that has the folder as part of a bigger one; the closest. */
  const around = paths.map((path, i) => sources.filter((s) => ownerOf(s) === ownerOf(sourceAt(i)) && isInside(path, folderOf(s))).toSorted((a, b) => b.length - a.length)[0] ?? "");
  const statuses = useQueries({ queries: paths.map((path, i) => fit(rulesQuery(repo, around[i] ?? "", path, true))) });
  return paths.map((path, i): FolderFacts => {
    const { data: check, error } = checks[i] ?? {};
    const { data: draft, error: undrafted } = drafts[i] ?? {};
    const source = sourceAt(i);
    const problem = error?.message ?? (check && !check.ok ? check.error : null) ?? undrafted?.message ?? null;
    const { data: measure, error: unseen, isPending = true, isPlaceholderData = false } = measures[i] ?? {};
    return {
      path, source, problem,
      snapshots: check?.ok ? check.snapshots : 0, policy: check?.ok ? check.policy : undefined,
      within: around[i] && statuses[i]?.data?.excluded === false ? folderOf(around[i]) : null,
      size: measure?.size ?? sizes[i]?.data?.size ?? null, files: measure?.files ?? sizes[i]?.data?.files ?? null,
      rulesFrom: targetOf(draft?.definition["files.ignore"] ?? "(global)"), rules: inEffect(draft).files?.ignore ?? [],
      draft, measure, unseen: measure ? null : unseen?.message ?? null, isMeasuring: !problem && (isPending || isPlaceholderData),
    };
  });
}
