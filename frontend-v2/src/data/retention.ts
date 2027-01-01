import { keepPreviousData, queryOptions } from "@tanstack/react-query";
import { create } from "zustand";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { repoKey } from "./areas";
import { GLOBAL, targetOf } from "./policies";

/** How many snapshots a policy keeps, by kopia's six counts. */
export const COUNTS = ["latest", "hourly", "daily", "weekly", "monthly", "annual"] as const;
export type Count = (typeof COUNTS)[number];
export type Counts = Readonly<Record<Count, number>>;
/** Counts to try. One that is left out stays as it is in force. */
export type Tried = Readonly<Partial<Record<Count, number>>>;

const FIELD: Readonly<Record<Count, string>> = {
  latest: "retention.keepLatest", hourly: "retention.keepHourly", daily: "retention.keepDaily", weekly: "retention.keepWeekly", monthly: "retention.keepMonthly", annual: "retention.keepAnnual",
};
export const fieldsOf = (tried: Tried): Record<string, number> => Object.fromEntries(COUNTS.flatMap((c) => { const n = tried[c]; return n === undefined ? [] : [[FIELD[c], n]]; }));
/** The retention among some fields of a policy. */
export const triedOf = (fields: Readonly<Record<string, unknown>>): Tried => Object.fromEntries(COUNTS.flatMap((c) => { const n = fields[FIELD[c]]; return typeof n === "number" ? [[c, n]] : []; }));
export const isRetention = (path: string): boolean => path.startsWith("retention.");

/** What is typed in Simulate, by repository and source, so that coming back finds it. */
const useTries = create<Readonly<Record<string, Tried>>>()(() => ({}));
const NOTHING: Tried = {};
const keyOf = (repo: string, source: string) => `${repo}|${source}`;
export const useTried = (repo: string, source: string): Tried => useTries((all) => all[keyOf(repo, source)]) ?? NOTHING;
export const setTried = (repo: string, source: string, tried: Tried): void => useTries.setState({ [keyOf(repo, source)]: tried });

/** Changes of retentions, each in the policy it is to be written to. A value of null goes back to being inherited. */
export type RetentionWrite = Readonly<{ target: string; fields: Readonly<Record<string, unknown>> }>;
export type RetentionEffect = Answer<"/api/policies/retention-effect", "post">;

/** What the changes do to the snapshots there are, over every source they reach. `list`: also which ones go. */
export const effectQuery = (repo: string, writes: readonly RetentionWrite[], list = false) => queryOptions({
  queryKey: repoKey("simulate", repo, "effect", writes, list),
  queryFn: ({ signal }) => api.post("/api/policies/retention-effect", { repo, writes: writes.map((w) => ({ target: w.target, fields: { ...w.fields } })), list }, { signal }),
  placeholderData: keepPreviousData,
});

/** The policies some counts come from, each once: the one most of them come from first. */
export function originsOf(from: Readonly<Record<Count, string>>, counts: readonly Count[] = COUNTS): string[] {
  const names = counts.map((c) => targetOf(from[c]));
  const often = (name: string) => names.filter((n) => n === name).length;
  return [...new Set(names)].toSorted((a, b) => often(b) - often(a) || Number(a === GLOBAL) - Number(b === GLOBAL));
}
