import { queryOptions } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { api } from "@/api/client";
import { savePrefs } from "@/state/prefs";
import { notifyFailure } from "@/ui/notice";
import { appQuery } from "./app";
import { repoKey } from "./areas";
import { queryClient } from "./client";
import { useTabQuery } from "./tabQuery";

/** "user@computer:folder" → its two halves. */
export const ownerOf = (source: string): string => source.split(":")[0] ?? "";
export const folderOf = (source: string): string => (source.includes(":") ? source.slice(source.indexOf(":") + 1) : source);

/** Folders in alphabetical order, network shares after the drives. */
export function folderKey(source: string): string {
  const folder = folderOf(source).toLowerCase();
  return `${folder.startsWith("\\\\") ? 1 : 0}|${folder}`;
}

/** Stands for every source of a repository at once, in requests and saved choices. */
export const EVERY_SOURCE = "*ALL*";

const DRAFT = "BLINKDISK-DRAFT-";

/** A source by its folder, with its owner where two computers back up the same one. */
export function useSourceName(repo: string): (source: string) => string {
  const { t } = useTranslation("common");
  const { data: sources = [] } = useTabQuery(sourcesQuery(repo));
  const holders = new Map<string, number>();
  for (const s of sources) holders.set(folderKey(s), (holders.get(folderKey(s)) ?? 0) + 1);
  return (source) => {
    const folder = folderOf(source);
    if (source.startsWith(DRAFT)) return t("blinkdiskDraft", { folder });
    return (holders.get(folderKey(source)) ?? 0) > 1 ? `${folder} (${ownerOf(source)})` : folder;
  };
}

/** Every folder with snapshots in a repository, as "user@computer:folder". */
export const sourcesQuery = (repo: string) => queryOptions({
  queryKey: repoKey("sources", repo),
  queryFn: async ({ signal }) => (await api.get("/api/sources", { query: { repo }, signal }) as { sources?: string[] }).sources ?? [],
});

/** How this computer is called in a repository, as "user@computer". */
export const clientQuery = (repo: string) => queryOptions({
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
  const { data: sources = [] } = useTabQuery(sourcesQuery(repo));
  const { data: mine = "" } = useTabQuery(clientQuery(repo));
  const { data: saved } = useTabQuery({ ...appQuery, select: (s) => s.settings.kopialens?.owner_filter_by_repo as Record<string, string> | undefined });
  const value = saved?.[repo] ?? "all";
  const owners = [...new Set(sources.map(ownerOf))].toSorted();
  return {
    value,
    mine,
    others: owners.filter((o) => o !== mine),
    offered: owners.length > 1 || (owners.length === 1 && !!mine && owners[0] !== mine),
    choose: (next) => {
      const all = queryClient.getQueryData(appQuery.queryKey)?.settings.kopialens?.owner_filter_by_repo as Record<string, string> | undefined;
      savePrefs({ owner_filter_by_repo: { ...all, [repo]: next } }).catch(notifyFailure);
    },
    matches: (source) => value === "all" || ownerOf(source) === (value === "me" ? mine : value),
  };
}
