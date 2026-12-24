import { create } from "zustand";
import { openTab, useView } from "@/address/view";
import { EVERY_SOURCE, type OwnerFilter, sourcesQuery, useOwnerFilter } from "@/data/owners";
import { queryClient } from "@/data/client";
import { appQuery } from "@/data/app";
import { useTabQuery } from "@/data/tabQuery";
import { savePrefs, usePref } from "@/state/prefs";
import { notifyFailure } from "@/ui/notice";

/** What the tab's address can say. An empty source is the one chosen last; `view` is "simulate" for trying a retention policy. */
export const SNAPSHOTS = { source: "", view: "" };

type BySource = Record<string, string> | undefined;
const saveSource = (repo: string, source: string): void => {
  const all = queryClient.getQueryData(appQuery.queryKey)?.settings.kopialens?.snap_source_by_repo as BySource;
  void savePrefs({ snap_source_by_repo: { ...all, [repo]: source } }).catch(notifyFailure);
};

interface Place {
  /** One source, or EVERY_SOURCE. */
  source: string;
  every: boolean;
  sources: readonly string[];
  owners: OwnerFilter;
  simulating: boolean;
  choose: (source: string) => void;
  show: (view: "" | "simulate") => void;
}

/** Which source the list and Simulate are about: both share it, and Tree keeps its own. */
export function usePlace(repo: string): Place {
  const [view, change] = useView(repo, "snapshots", SNAPSHOTS);
  const { data: sources } = useTabQuery(sourcesQuery(repo));
  const saved = (usePref("snap_source_by_repo") as BySource)?.[repo];
  const owners = useOwnerFilter(repo);
  const simulating = view.view === "simulate";
  const wanted = view.source || saved || EVERY_SOURCE;
  const isThere = !sources || sources.includes(wanted);
  const source = isThere && (simulating || owners.matches(wanted)) ? wanted : EVERY_SOURCE;
  return {
    source, every: source === EVERY_SOURCE, owners, simulating,
    sources: (sources ?? []).filter((s) => simulating || owners.matches(s)),
    choose: (next) => { saveSource(repo, next); change({ source: next }); },
    show: (next) => change({ view: next }, true),
  };
}

export type Policy = Record<(typeof RULES)[number], number>;
export const RULES = ["latest", "hourly", "daily", "weekly", "monthly", "annual"] as const;

/** What was simulated last, by repository and source, so that coming back finds it. */
export interface Run {
  /** Null: the policy the boxes open with. */
  policy: Policy | null;
  /** Works it out again although there is a saved result. */
  refresh: boolean;
  /** Tells one press of the button from the next. */
  at: number;
}
export const useRuns = create<Readonly<Record<string, Run>>>()(() => ({}));
export const runKey = (repo: string, source: string): string => `${repo}|${source}`;
export const startRun = (repo: string, source: string, policy: Policy | null, refresh = false): void =>
  useRuns.setState({ [runKey(repo, source)]: { policy, refresh, at: Date.now() } });

/** "Simulate this source", from other screens. */
export function simulateSource(repo: string, source: string): void {
  saveSource(repo, source);
  startRun(repo, source, null);
  openTab(repo, "snapshots", { source, view: "simulate" });
}
