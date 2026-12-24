import { useQueries, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { EVERY_SOURCE } from "@/data/owners";
import { type SnapshotList, snapshotListQuery } from "@/data/snapshots";
import { useFitted } from "@/data/tabQuery";
import * as format from "@/format/format";
import { whenIdle } from "@/ui/later";
import type { BackupPlace } from "./places";

/** One folder backed up once. */
export interface Run {
  source: string;
  at: number;
  seconds: number;
  /** New bytes, where that was worked out. */
  added: number | null;
}

export const DAY = 86_400_000;
/** How many days the marks beside a place go back, today included. */
export const DAYS = 14;

/** Midnight, `back` days before the day of `now`. A day can have 23 or 25 hours. */
export function dayStart(now: number, back = 0): number {
  const day = new Date(now);
  day.setHours(0, 0, 0, 0);
  day.setDate(day.getDate() - back);
  return day.getTime();
}

/** The places with what their backups themselves say, where there is no index that would. */
export const withRuns = (places: readonly BackupPlace[], runs: ReadonlyMap<string, readonly Run[]>, now: number): BackupPlace[] =>
  places.map((p) => { const at = runs.get(p.id)?.[0]?.at; return p.isNew && at !== undefined ? { ...p, last: Math.min(at, now) } : p; });

/** A repository can hold tens of thousands of snapshots; only the last days are kept here, newest first. */
function lately({ snapshots }: SnapshotList): Run[] {
  const from = dayStart(Date.now(), DAYS);
  return snapshots.flatMap(({ source, start_time, end_time, churn }) => {
    const at = format.toDate(start_time).getTime();
    return at < from ? [] : [{ source, at, seconds: Math.max(0, (format.toDate(end_time).getTime() - at) / 1000), added: churn }];
  }).toSorted((a, b) => b.at - a.at);
}

const CALM = 800;

/**
 * What ran in the last days, for each repository. The lists are long, so they load one after another once
 * the page stands.
 */
export function useRuns(places: readonly BackupPlace[] | undefined): ReadonlyMap<string, readonly Run[]> {
  const fit = useFitted();
  const client = useQueryClient();
  const [isCalm, setIsCalm] = useState(false);
  const stands = !!places?.length && places.every((p) => !p.isLoading);
  useEffect(() => {
    if (!stands) return;
    const timer = setTimeout(() => whenIdle(() => setIsCalm(true)), CALM);
    return () => clearTimeout(timer);
  }, [stands]);
  const asked = (places ?? []).filter((p) => p.kind === "kopia" && (p.sources?.length || p.isNew)).map((p) => ({ id: p.id, query: snapshotListQuery(p.id, EVERY_SOURCE) }));
  const isDone = ({ query }: (typeof asked)[number]) => (client.getQueryState(query.queryKey)?.status ?? "pending") !== "pending";
  const answers = useQueries({
    queries: asked.map(({ query }, i) => fit({ ...query, refetchInterval: false as const, select: lately, enabled: isCalm && asked.slice(0, i).every(isDone) })),
  });
  return new Map(asked.flatMap(({ id }, i) => { const runs = answers[i]?.data; return runs ? [[id, runs] as const] : []; }));
}
