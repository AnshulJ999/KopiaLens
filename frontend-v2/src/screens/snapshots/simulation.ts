import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { appKey } from "@/data/areas";
import { EVERY_SOURCE } from "@/data/owners";
import { GLOBAL, policyQuery } from "@/data/policies";
import { analyze, snapshotListQuery } from "@/data/snapshots";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { usePref } from "@/state/prefs";
import { i18next } from "@/text/i18n";
import { FAILED, PENDING, type Value } from "@/ui/table/columns";
import { type Policy, RULES, runKey, useRuns } from "./place";

type Simulation = Answer<"/api/simulate", "post">;
export type OneSource = Extract<Simulation, { snapshots: unknown }>;
export type AllSources = Extract<Simulation, { rows: unknown }>;
export type SimulatedSource = AllSources["rows"][number];
export interface SimulatedSnapshot extends Omit<OneSource["snapshots"][number], "frees"> { frees: Value<number> }

/** What kopia keeps where no policy says otherwise. */
const KOPIA: Policy = { latest: 10, hourly: 48, daily: 7, weekly: 4, monthly: 24, annual: 3 };
const FIELD = { latest: "keepLatest", hourly: "keepHourly", daily: "keepDaily", weekly: "keepWeekly", monthly: "keepMonthly", annual: "keepAnnual" } as const;

const read = (of: (rule: (typeof RULES)[number]) => unknown): Policy =>
  Object.fromEntries(RULES.map((rule) => { const value = of(rule); return [rule, value === null || value === undefined || value === "" ? KOPIA[rule] : Number(value) || 0]; })) as Policy;

/** The policy tried last on this repository, or else what its Global policy keeps. Undefined until that is known. */
export function useFirstPolicy(repo: string): Policy | undefined {
  const saved = (usePref("sim_policy_by_repo") as Record<string, Partial<Policy>> | undefined)?.[repo];
  const { data, isError } = useTabQuery({ ...policyQuery(repo, GLOBAL), enabled: !saved });
  if (saved) return read((rule) => saved[rule]);
  if (!data) return isError ? KOPIA : undefined;
  const { retention = {} } = data.defined as { retention?: Record<string, unknown> };
  return read((rule) => retention[FIELD[rule]]);
}

/**
 * What a policy would keep. A result stays until the next run, whatever happens to the repository
 * meanwhile, so it isn't kept with the answers that load again by themselves.
 */
const simulationQuery = (repo: string, source: string, policy: Policy, { at, refresh, savedOnly }: { at: number; refresh: boolean; savedOnly: boolean }) => queryOptions({
  queryKey: appKey("simulation", repo, source, policy, at),
  queryFn: async ({ signal }) => {
    const answer = await api.post("/api/simulate", { repo, refresh, policy, cached_only: savedOnly, ...(source !== EVERY_SOURCE && { source }) }, { signal });
    if ("snapshots" in answer && !answer.frees_ready) await analyze(repo, source);
    return answer;
  },
  staleTime: Infinity,
});

/** The last run for a source. For all of them, a saved result for the policy in the boxes shows without one. */
export function useSimulation(repo: string, source: string, first: Policy | undefined) {
  const run = useRuns((all) => all[runKey(repo, source)]);
  const every = source === EVERY_SOURCE;
  const policy = run?.policy ?? first ?? KOPIA;
  const query = useTabQuery({ ...simulationQuery(repo, source, policy, run ? { ...run, savedOnly: false } : { at: 0, refresh: false, savedOnly: true }), enabled: !!first && (!!run || every) });
  const { data } = query;
  const one = data && "snapshots" in data ? data : undefined;
  const all = data && "rows" in data ? data : undefined;

  // What each snapshot frees comes from the analysis; where that is missing it was started, and fills in.
  const waits = !!one && !one.frees_ready;
  const { data: list, isFetching } = useTabQuery({ ...snapshotListQuery(repo, source), enabled: waits });
  const isOver = !!list && !list.analyzing && !isFetching;
  const known = new Map(isOver && list.analysis_fresh ? list.snapshots.map((s) => [s.id, s.reclaimable]) : []);
  const freed = (id: string, frees: number | null): Value<number> => frees ?? known.get(id) ?? (isOver || !waits ? FAILED : PENDING);
  // The table puts the deleted ones first; within them, and within the kept ones, what frees most comes first.
  const amount = ({ frees }: SimulatedSnapshot) => (typeof frees === "number" ? frees : -1);
  const snapshots = one?.snapshots.map((s): SimulatedSnapshot => ({ ...s, frees: freed(s.id, s.frees) })).toSorted((a, b) => amount(b) - amount(a));
  return { one, all, snapshots, running: query.isFetching && !!run, error: query.error };
}

const BIGGEST = 5;
const t = i18next.getFixedT(null, "simulate");

/** "Photos · keeps 12 of 40 snapshots · deletes 28 · frees 41 GB" */
export function lineOfOne(name: string, one: OneSource, snapshots: readonly SimulatedSnapshot[]): string {
  const deleted = snapshots.filter((s) => !s.kept).map((s) => s.frees);
  const known = deleted.filter((frees) => typeof frees === "number").toSorted((a, b) => b - a);
  return [
    name, t("line.keeps", { keep: one.keep_snapshots, count: one.total_snapshots }), t("line.deletes", { count: one.delete_snapshots }), t("line.frees", { size: format.size(one.reclaim) }),
    ...(deleted.length > BIGGEST && known.length === deleted.length ? [t("line.biggest", { size: format.size(known.slice(0, BIGGEST).reduce((sum, n) => sum + n, 0)) })] : []),
  ].join(" · ");
}

export const lineOfAll = ({ combined_reclaim: all, sum_per_source: sum, shared_between_sources: shared, cached, computed_at: at }: AllSources): string => [
  t("line.total", { size: format.size(all) }), t("line.sum", { sum: format.size(sum), shared: format.size(shared) }), ...(cached ? [at ? t("line.savedAt", { when: format.moment(at) }) : t("line.saved")] : []),
].join(" · ");
