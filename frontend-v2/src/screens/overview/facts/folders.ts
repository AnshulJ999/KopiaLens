import { folderKey, folderOf, ownerOf } from "@/data/owners";
import type { DashboardRow } from "@/screens/dashboard/data";
import { lastWhole } from "@/screens/dashboard/stopped";
import { isInside } from "@/screens/newbackup/choices";
import { type BackupPlace, isLate, ms } from "./places";

/** A folder in one of the repositories it is backed up to. */
export interface FolderAt {
  row: DashboardRow;
  last: number | null;
  isLate: boolean;
}

/** One folder of one computer, with every repository that has it. */
export interface BackedUpFolder {
  source: string;
  folder: string;
  /** Whose it is, where two computers back up a folder of the same name. */
  owner: string | null;
  at: ReadonlyMap<string, FolderAt>;
  last: number | null;
  next: number | null;
  isLate: boolean;
  /** It is late, and nobody has put that aside yet. */
  leads: boolean;
  /** No other repository has it, not even as part of a bigger folder. */
  isOnly: boolean;
  /** Of its newest backup, the biggest where repositories leave out different things. */
  size: number | null;
}

/** A folder in one repository, as a name for what was put aside. */
export const lateKey = (place: string, source: string): string => `${place}|${source}`;

/** How many folders are backed up, each counted once wherever it goes. */
export const countFolders = (places: readonly BackupPlace[]): number => new Set(places.flatMap((p) => p.sources?.map((r) => r.source.toLowerCase()) ?? [])).size;

/** What the list is sorted by: a column, or the repository with this id. */
export interface FolderSort { by: string; descending: boolean }

/** In the order of a column. What has no value there comes last both ways. */
export function sortedBy(folders: readonly BackedUpFolder[], sort: FolderSort | null): readonly BackedUpFolder[] {
  if (!sort) return folders;
  const { by, descending } = sort;
  const way = descending ? -1 : 1;
  if (by === "folder") return folders.toSorted((a, b) => way * a.folder.localeCompare(b.folder, undefined, { numeric: true, sensitivity: "base" }));
  const valueOf = (f: BackedUpFolder) => (by === "size" ? f.size : by === "next" ? f.next : f.at.get(by)?.last ?? null);
  return folders.toSorted((a, b) => {
    const [x, y] = [valueOf(a), valueOf(b)];
    return x === null || y === null ? Number(x === null) - Number(y === null) : way * (x - y);
  });
}

/**
 * Every folder of every repository: the ones that are late first, then by their last backup, the newest
 * first. `known`: late ones the user has put aside already, which stay marked but don't lead the list.
 */
export function foldersOf(places: readonly BackupPlace[], now: number, known: ReadonlySet<string>): BackedUpFolder[] {
  const holders = places.filter((p) => p.sources);
  const found = new Map<string, { source: string; at: Map<string, FolderAt>; nexts: number[] }>();
  for (const place of holders) {
    for (const row of place.sources ?? []) {
      const key = row.source.toLowerCase();
      const folder = found.get(key) ?? { source: row.source, at: new Map<string, FolderAt>(), nexts: [] };
      found.set(key, folder);
      const last = ms(lastWhole(row));
      folder.at.set(place.id, { row, last: last === null ? null : Math.min(last, now), isLate: !place.demo && isLate(row, now) });
      const next = ms(row.next_snapshot);
      if (next !== null && next > now && place.engine?.state !== "paused") folder.nexts.push(next);
    }
  }
  const owners = new Map<string, Set<string>>();
  for (const { source } of found.values()) {
    const all = owners.get(folderKey(source)) ?? new Set();
    owners.set(folderKey(source), all.add(ownerOf(source).toLowerCase()));
  }
  const isElsewhere = (source: string, at: ReadonlyMap<string, FolderAt>) => holders.some((p) => !at.has(p.id)
    && p.sources?.some((r) => ownerOf(r.source).toLowerCase() === ownerOf(source).toLowerCase() && isInside(folderOf(source), folderOf(r.source))));
  return [...found.values()].map(({ source, at, nexts }): BackedUpFolder => {
    const lasts = [...at.values()].flatMap((a) => (a.last === null ? [] : [a.last]));
    const sizes = [...at.values()].flatMap((a) => (a.row.logical_latest === null ? [] : [a.row.logical_latest]));
    return {
      source, at, folder: folderOf(source), owner: (owners.get(folderKey(source))?.size ?? 0) > 1 ? ownerOf(source) : null,
      last: lasts.length ? Math.max(...lasts) : null, next: nexts.length ? Math.min(...nexts) : null, isLate: [...at.values()].some((a) => a.isLate),
      isOnly: holders.length > 1 && at.size === 1 && !isElsewhere(source, at), size: sizes.length ? Math.max(...sizes) : null,
      leads: [...at].some(([place, a]) => a.isLate && !known.has(lateKey(place, a.row.source))),
    };
  }).toSorted((a, b) => Number(b.leads) - Number(a.leads) || (b.last ?? 0) - (a.last ?? 0));
}
