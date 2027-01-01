import { queryOptions } from "@tanstack/react-query";
import { create } from "zustand";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { appQuery } from "./app";
import { repoKey } from "./areas";
import { queryClient } from "./client";
import { freshnessQuery } from "./freshness";
import { useTabQuery } from "./tabQuery";

export type BzStatus = Answer<"/api/backblaze/status", "get">;

/** Backblaze's lists are being read, or will be as soon as another repository's index is done. */
export const isReading = (s: BzStatus): boolean => s.building || s.rebuild_queued || s.folder_change_pending;

/** How the last reading ended, for the header to say. */
export const useReadResult = create<{ at: number; error: string | null } | { at: null }>()(() => ({ at: null }));

const WHILE_READING = 1000;
const OTHERWISE = 30_000;

export const bzStatusQuery = (repo: string) => queryOptions({
  queryKey: repoKey("backblaze", repo, "status"),
  queryFn: async ({ signal, queryKey }) => {
    const before = queryClient.getQueryData<BzStatus>(queryKey);
    const now = await api.get("/api/backblaze/status", { signal });
    if (before && isReading(before) && !isReading(now)) {
      useReadResult.setState({ at: Date.now(), error: now.last_error });
      // It notices the new index and says which answers are out of date.
      void queryClient.invalidateQueries({ queryKey: freshnessQuery.queryKey });
    }
    return now;
  },
  staleTime: 0,
  refetchInterval: ({ state }) => (state.data && isReading(state.data) ? WHILE_READING : OTHERWISE),
});

/** Reads Backblaze's lists again. It never changes anything of Backblaze's. */
export async function readAgain(repo: string): Promise<void> {
  await api.post("/api/backblaze/refresh");
  await queryClient.invalidateQueries({ queryKey: bzStatusQuery(repo).queryKey });
}

/** Loads the open page again from what is already indexed. */
export const reloadBackblaze = (repo: string): Promise<void> => queryClient.invalidateQueries({ queryKey: repoKey("backblaze", repo) });

// ---- the drives, and how paths are written on the computer they belong to ----

export interface Volumes {
  sep: string;
  drives: readonly { drive: string; label: string; root: string }[];
  /** False for another computer's data, which says nothing about this one's files. */
  here: boolean;
  computer: string;
}

const volumesOf = ({ sep = "\\", drives = [], this_computer, computer }: BzStatus): Volumes => ({
  sep, drives: drives.map(({ drive, label, root }) => ({ drive, label, root })), here: this_computer !== false, computer,
});
const NONE: Volumes = { sep: "\\", drives: [], here: true, computer: "" };

/** Stays the same object until a drive comes or goes, so tables made from it are not built again. */
export function useVolumes(repo: string): Volumes {
  const { data } = useTabQuery({ ...bzStatusQuery(repo), select: volumesOf });
  return data ?? NONE;
}

const find = ({ drives }: Volumes, key: string) => drives.find((d) => d.drive === key);
export const driveLabel = (v: Volumes, key: string | null): string => find(v, key ?? "")?.label ?? (key ? `${key}:` : "");
export const driveRoot = (v: Volumes, key: string): string => find(v, key)?.root ?? `${key}:\\`;
/** Backblaze's own order: "/" comes first on a Mac. */
export const driveOrder = (v: Volumes, key: string): number => {
  const at = v.drives.findIndex((d) => d.drive === key);
  return at < 0 ? v.drives.length : at;
};

/** The drive a path is on: the longest root it starts with, since a Mac's "/" holds "/Volumes/X". */
export function driveOf({ sep, drives }: Volumes, path: string): string | null {
  const p = path.toLowerCase();
  let best: string | null = null;
  let length = -1;
  for (const { drive, root } of drives) {
    const r = root.toLowerCase();
    const bare = r.length > 1 && r.endsWith(sep) ? r.slice(0, -1) : r;
    if ((p === bare || p.startsWith(r)) && r.length > length) [best, length] = [drive, r.length];
  }
  return best;
}

const bare = ({ sep }: Volumes, path: string): string => {
  let p = path;
  while (p.endsWith(sep)) p = p.slice(0, -sep.length);
  return p;
};
export const joinPath = (v: Volumes, folder: string, name: string): string => bare(v, folder) + v.sep + name;

/** The way down to a folder, from its drive on. */
export function crumbsOf(v: Volumes, path: string): { label: string; path: string }[] {
  if (!path) return [];
  const key = driveOf(v, path);
  const root = key === null ? (path.split(v.sep)[0] ?? "") + v.sep : driveRoot(v, key);
  const crumbs = [{ label: key === null ? bare(v, root) || v.sep : driveLabel(v, key), path: root }];
  for (const name of path.slice(root.length).split(v.sep).filter(Boolean)) {
    crumbs.push({ label: name, path: joinPath(v, crumbs.at(-1)?.path ?? "", name) });
  }
  return crumbs;
}

/** The folder a file or folder is in. */
export const parentOf = (v: Volumes, path: string): string => crumbsOf(v, path).at(-2)?.path ?? path;

// ---- settings ----

const NO_FOLDERS: readonly string[] = [];
/** Folders the user wants to see as one row each (Settings > Backblaze). */
export function useCollapsedFolders(): readonly string[] {
  const { data } = useTabQuery({ ...appQuery, select: (s) => s.settings.backblaze?.collapse_prefixes });
  return data ?? NO_FOLDERS;
}

/** Whether a folder is, is in, or holds a repository KopiaLens knows, or a folder the user collapses. */
export function useKnownFolders({ sep, here }: Volumes): (folder: string) => boolean {
  const { data: repos = [] } = useTabQuery({
    ...appQuery, select: (s) => s.repos.flatMap(({ storage }) => (storage?.type === "filesystem" && storage.config?.path) || []),
  });
  const own = useCollapsedFolders();
  const known = [...(here ? repos : []), ...own].map((p) => p.toLowerCase().replaceAll("/", sep));
  const within = (inner: string, outer: string) => inner === outer || inner.startsWith(outer.endsWith(sep) ? outer : outer + sep);
  return (folder) => {
    const f = folder.toLowerCase();
    return known.some((k) => within(f, k) || within(k, f));
  };
}
