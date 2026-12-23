import { queryOptions, useQuery } from "@tanstack/react-query";
import { api } from "@/api/client";
import { savePrefs } from "@/state/prefs";
import { appQuery } from "./app";
import { repoKey } from "./areas";
import { queryClient } from "./client";

/** "user@computer:folder" → its two halves. */
export const ownerOf = (source: string): string => source.split(":")[0] ?? "";
export const folderOf = (source: string): string => (source.includes(":") ? source.slice(source.indexOf(":") + 1) : source);

/** Every folder with snapshots in a repository, as "user@computer:folder". */
export const sourcesQuery = (repo: string) => queryOptions({
  queryKey: repoKey("sources", repo),
  queryFn: async ({ signal }) => (await api.get("/api/sources", { query: { repo }, signal }) as { sources?: string[] }).sources ?? [],
});

/** How this computer is called in a repository. */
const clientQuery = (repo: string) => queryOptions({
  queryKey: repoKey("sources", repo, "client"),
  queryFn: async ({ signal }) => {
    const { user, host } = await api.get("/api/client", { query: { repo }, signal }) as { user?: string; host?: string };
    return user && host ? `${user}@${host}` : "";
  },
  staleTime: Infinity,
});

export interface OwnerFilter {
  /** "all", "me", or one "user@computer". */
  value: string;
  mine: string;
  others: string[];
  /** There is something to choose: another computer, or none of this one's. */
  offered: boolean;
  choose: (value: string) => void;
  matches: (source: string) => boolean;
}

/** Whose backups a repository's screens show. Remembered per repository. */
export function useOwnerFilter(repo: string): OwnerFilter {
  const { data: sources = [] } = useQuery(sourcesQuery(repo));
  const { data: mine = "" } = useQuery(clientQuery(repo));
  const { data: saved } = useQuery({ ...appQuery, select: (s) => s.settings.kopialens?.owner_filter_by_repo as Record<string, string> | undefined });
  const value = saved?.[repo] ?? "all";
  const owners = [...new Set(sources.map(ownerOf))].toSorted();
  return {
    value,
    mine,
    others: owners.filter((o) => o !== mine),
    offered: owners.length > 1 || (owners.length === 1 && !!mine && owners[0] !== mine),
    choose: (next) => {
      const all = queryClient.getQueryData(appQuery.queryKey)?.settings.kopialens?.owner_filter_by_repo as Record<string, string> | undefined;
      void savePrefs({ owner_filter_by_repo: { ...all, [repo]: next } });
    },
    matches: (source) => value === "all" || ownerOf(source) === (value === "me" ? mine : value),
  };
}
