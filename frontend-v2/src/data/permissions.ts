import { queryOptions, useQuery } from "@tanstack/react-query";
import { type Level, type Permissions, whyOff } from "@/actions/action";
import { api } from "@/api/client";
import { type AppState, appQuery, repoKind } from "./app";
import { appKey } from "./areas";

interface WriteMode {
  global: Level;
  repos: Record<string, { mode: Level; kopia_readonly: boolean }>;
}

interface Licence {
  state?: string;
  plan?: string;
  name?: string;
  /** Pro features this licence doesn't include. */
  locked?: string[];
  /** Every Pro feature, with a sentence about it. */
  features?: Record<string, string>;
  expires?: string | null;
  pricing_url?: string;
  /** This whole KopiaLens is a demo: everything runs, and what is Pro is marked. */
  demo?: boolean;
  demo_hint?: boolean;
}

export const writeModeQuery = queryOptions({
  queryKey: appKey("write-mode"),
  queryFn: ({ signal }) => api.get("/api/write-mode", { signal }) as Promise<WriteMode>,
});

export const licenceQuery = queryOptions({
  queryKey: appKey("licence"),
  queryFn: ({ signal }) => api.get("/api/licence", { signal }) as Promise<Licence>,
});

/** Whether this licence leaves a Pro feature out, for what belongs to the whole app and no repository. */
export const useIsLocked = (feature: string): boolean => useQuery({ ...licenceQuery, select: (l) => !!l.locked?.includes(feature) }).data ?? false;

const nothing: ReadonlySet<string> = new Set();
const kindOf = (state: AppState, id: string) => {
  const repo = state.repos.find((r) => r.id === id);
  return { kind: repo ? repoKind(repo) : "kopia" as const, demo: !!repo?.demo };
};

/** What the user may do in a repository, as far as the screens show it. The server has the last word. */
export function usePermissions(repo: string): Permissions {
  const { data: opened } = useQuery({ ...appQuery, select: (state) => kindOf(state, repo) });
  const { data: modes } = useQuery(writeModeQuery);
  const { data: licence } = useQuery(licenceQuery);
  const mode = modes?.repos[repo];
  return {
    repoKind: opened?.kind ?? "kopia",
    level: mode?.mode ?? modes?.global ?? "full",
    connectedReadOnly: mode?.kopia_readonly ?? false,
    // Everything is unlocked on sample data.
    lockedFeatures: licence?.locked && !opened?.demo ? new Set(licence.locked) : nothing,
    markedFeatures: licence?.demo ? new Set(Object.keys(licence.features ?? {})) : licence?.locked ? new Set(licence.locked) : nothing,
  };
}

/** The same for something that is done in several kopia repositories at once: the first reason against it. */
export function useWhyOffIn(repos: readonly string[], level: Exclude<Level, "read_only">): string | null {
  const may = usePermissions(repos[0] ?? "");
  const { data: modes } = useQuery(writeModeQuery);
  const one = (repo: string) => whyOff(level, { ...may, repoKind: "kopia", level: modes?.repos[repo]?.mode ?? modes?.global ?? "full", connectedReadOnly: modes?.repos[repo]?.kopia_readonly ?? false });
  return repos.map(one).find((why) => why !== null) ?? null;
}

/** Why something that needs `level` can't run in a repository now; null when it can. */
export const useWhyOff = (repo: string, level: Exclude<Level, "read_only">): string | null => whyOff(level, usePermissions(repo));
