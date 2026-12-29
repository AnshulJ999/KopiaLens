import { keepPreviousData, queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { repoKey } from "@/data/areas";
import { EVERY_SOURCE } from "@/data/owners";
import { COUNTS, type Count, type Tried } from "@/data/retention";
import * as format from "@/format/format";
import { i18next } from "@/text/i18n";

type Simulation = Answer<"/api/simulate", "post">;
export type OneSource = Extract<Simulation, { snapshots: unknown }>;
export type AllSources = Extract<Simulation, { rows: unknown }>;
export type SimulatedSnapshot = OneSource["snapshots"][number];
export type SimulatedSource = AllSources["rows"][number];

/** What some counts would keep, on top of what is in force for each source. */
export const simulationQuery = (repo: string, source: string, tried: Tried) => queryOptions({
  queryKey: repoKey("simulate", repo, source, tried),
  queryFn: ({ signal }) => api.post("/api/simulate", { repo, policy: { ...tried }, ...(source !== EVERY_SOURCE && { source }) }, { signal }),
  // The result before stays while the next one is worked out, but only for the same source.
  placeholderData: (before, last) => (last?.queryKey[2] === source ? keepPreviousData(before) : undefined),
});
export const oneOf = (data: Simulation | undefined): OneSource | undefined => (data && "snapshots" in data ? data : undefined);
export const allOf = (data: Simulation | undefined): AllSources | undefined => (data && "rows" in data ? data : undefined);

/** What is in force where folders agree on it; null where they don't. */
export const commonOf = (rows: readonly SimulatedSource[]): Record<Count, number | null> =>
  Object.fromEntries(COUNTS.map((c) => [c, rows.every((r) => r.in_force[c] === rows[0]?.in_force[c]) ? rows[0]?.in_force[c] ?? null : null])) as Record<Count, number | null>;

const BIGGEST = 5;
const t = i18next.getFixedT(null, "simulate");

/** "keeps 12 of 40 snapshots · deletes 28 · frees 41 GB" */
export function lineOfOne(one: OneSource): string {
  const known = one.snapshots.flatMap((s) => (!s.kept && s.frees !== null ? [s.frees] : [])).toSorted((a, b) => b - a);
  return [
    t("line.keeps", { keep: format.count(one.keep_snapshots), count: one.total_snapshots }), t("line.deletes", { count: one.delete_snapshots }), ...(one.delete_snapshots ? [t("line.frees", { size: format.size(one.reclaim) })] : []),
    ...(known.length > BIGGEST && known.length === one.delete_snapshots ? [t("line.biggest", { size: format.size(known.slice(0, BIGGEST).reduce((sum, n) => sum + n, 0)) })] : []),
  ].join(" · ");
}

export function lineOfAll({ rows, combined_reclaim: all, sum_per_source: sum, shared_between_sources: shared }: AllSources): string {
  const count = rows.reduce((n, r) => n + r.delete_snapshots, 0);
  return [
    t("line.keeps", { keep: format.count(rows.reduce((n, r) => n + r.keep_snapshots, 0)), count: rows.reduce((n, r) => n + r.total_snapshots, 0) }), t("line.deletes", { count }),
    ...(count ? [t("line.total", { size: format.size(all) }), ...(shared > 0 ? [t("line.sum", { sum: format.size(sum), shared: format.size(shared) })] : [])] : []),
  ].join(" · ");
}
