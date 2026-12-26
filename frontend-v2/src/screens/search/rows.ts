import type { Item } from "@/actions/holders";
import { api } from "@/api/client";
import { repoKey } from "@/data/areas";
import { type Filled, forgetFilled, useFill } from "@/data/fill";
import { folderKey, folderOf, ownerOf } from "@/data/owners";
import { useFolderVersions } from "@/screens/tree/extras";
import { NOT_YET, NOTHING, type Value } from "@/ui/table/columns";
import type { FileHit, FolderHit, MixedHit, SearchView } from "./data";

/** A file or folder that was found. */
export interface SearchRow {
  id: string;
  item: Item;
  repoName: string;
  /** It is in another repository than the open one. */
  elsewhere: boolean;
  /** Stands for the files directly in the folder, without its subfolders. */
  loose: boolean;
  /** Whose it is, where two computers back up the same folder. */
  owner: string | null;
  size: number | null;
  physical: Value<number>;
  stored: Value<number>;
  frees: Value<number>;
  /** A folder's figure when the identical copies elsewhere go too. */
  withCopies?: Value<number>;
  sources: number;
  sourceName: string | null;
  ext: string;
  versions: Value<number>;
  /** Paths with this exact content; a folder has none. */
  copies: number | typeof NOTHING;
  lastSeen: string | null;
  firstSeen: string | null;
  files: number;
  deleted: number;
}

const AT_ONCE = 60;
const rowId = (open: string, repo: string, source: string, path: string) => `${repo === open ? "" : `${repo}|`}${source}|${path}`;
const known = (value: number | null | undefined): Value<number> => value ?? NOT_YET;

interface FolderValues {
  physical: Value<number>;
  stored: Value<number>;
  frees: Value<number>;
  withCopies?: Value<number>;
}

/** What the filters leave of a folder is what its figures are about, so they belong to the key. */
const folderFilters = (view: SearchView) => ({
  q: view.q, deleted_only: view.deleted, ...(view.source && { source: view.source }), ...(view.ext && { ext: view.ext }), ...(view.hide && { ext_exclude: view.hide }),
});

const isFolder = (hit: MixedHit | FileHit): hit is Extract<MixedHit, { kind: "folder" }> => "kind" in hit && hit.kind === "folder";

/** The figures of folder rows that weren't saved overnight: worked out for those on screen, one at a time. */
const idOfFolder = ({ path, loose }: { path: string; loose: boolean }) => (loose ? `loose:${path}` : path);
const FOLDERS = "search-folders";

/** Works a folder's figures out again, for when they couldn't be the first time. */
export const againFor = (repo: string, folder: { path: string; loose: boolean }): void => forgetFilled(repoKey("rowValues", repo, FOLDERS), idOfFolder(folder));

export function useFolderValues<Row>(repo: string, view: SearchView, folderIn: (row: Row) => { path: string; loose: boolean } | null) {
  const id = idOfFolder;
  const filters = folderFilters(view);
  const fill = useFill<Row, FolderValues>({
    key: repoKey("rowValues", repo, FOLDERS, filters),
    idOf: (row) => { const folder = folderIn(row); return folder ? id(folder) : ""; },
    needs: (row) => folderIn(row) !== null,
    batch: 1,
    ask: async ([row], signal) => {
      const folder = row && folderIn(row);
      if (!folder) return {};
      const found = await api.fill.post("/api/search/folder-values", { repo, folder: folder.path, loose: folder.loose, ...filters }, { signal });
      return { [id(folder)]: { physical: found.physical, stored: found.physical_all, frees: found.freeable ?? 0, withCopies: found.freeable_with_copies } };
    },
  });
  const valuesOf = (path: string, loose: boolean): FolderValues => {
    const value: Filled<FolderValues> | undefined = fill.values[id({ path, loose })];
    return typeof value === "object" ? value : { physical: value, stored: value, frees: value };
  };
  return { valuesOf, onVisible: fill.onVisible };
}

/** The rows of a list that has files, with the figures that are worked out as they come into view. */
export function useRows(repo: string, view: SearchView, hits: readonly (MixedHit | FileHit)[], names: { source: (source: string) => string; repo: (id: string) => string }) {
  const sizes = useFill<SearchRow, { stored: Value<number>; frees: Value<number> }>({
    key: repoKey("rowValues", repo, "search-files"),
    idOf: (row) => row.id,
    needs: (row) => !row.item.folder && (row.stored === undefined || row.frees === undefined),
    batch: AT_ONCE,
    ask: async (rows, signal) => {
      const byRepo = Map.groupBy(rows, (r) => r.item.repo);
      const found = await Promise.all([...byRepo].map(async ([id, list]) => {
        const { rows: got } = await api.fill.post("/api/search/versions", { repo: id, rows: list.map((r) => ({ source: r.item.source ?? "", full_path: r.item.path })) }, { signal });
        return got.map((g) => [rowId(repo, id, g.source, g.full_path), { stored: known(g.stored), frees: known(g.frees) }] as const);
      }));
      return Object.fromEntries(found.flat());
    },
  });
  const folders = useFolderValues<SearchRow>(repo, view, (row) => (row.item.folder && (row.stored === undefined || row.physical === undefined) ? { path: row.item.path, loose: row.loose } : null));
  const versions = useFolderVersions<SearchRow>(repo, (row) => (row.item.folder && !row.loose && row.versions === undefined ? row.item.path : null));

  const sourceNameOf = (source: string | null, count: number) => (source ? names.source(source) : count ? null : "");
  const rowOf = (hit: MixedHit | FileHit): SearchRow => {
    if (isFolder(hit)) {
      const later = folders.valuesOf(hit.full_path, hit.loose);
      return {
        id: `folder|${hit.loose}|${hit.full_path}`, item: { repo, path: hit.full_path, folder: true, source: hit.source, size: hit.size, physical: hit.physical }, repoName: names.repo(repo), elsewhere: false, loose: hit.loose, owner: null,
        size: hit.size, physical: hit.physical ?? later.physical, stored: hit.stored_all_versions ?? later.stored, frees: hit.frees_all_versions ?? later.frees, withCopies: hit.frees_with_copies ?? later.withCopies,
        sources: hit.sources, sourceName: sourceNameOf(hit.source, hit.sources), ext: "", versions: hit.loose ? NOTHING : hit.versions ?? versions.values[hit.full_path], copies: NOTHING,
        lastSeen: hit.last_seen, firstSeen: hit.first_seen, files: hit.files, deleted: hit.deleted_files,
      };
    }
    const from = hit.repo ?? repo;
    const id = rowId(repo, from, hit.source, hit.full_path);
    const later = sizes.values[id];
    const [stored, frees]: [Value<number>, Value<number>] = typeof later === "object" ? [later.stored, later.frees] : [later, later];
    const name = names.source(hit.source);
    return {
      id, item: { repo: from, path: hit.full_path, folder: false, source: hit.source, size: hit.size, physical: hit.physical }, repoName: names.repo(from), elsewhere: from !== repo, loose: false,
      owner: name === folderOf(hit.source) ? null : ownerOf(hit.source),
      // Sorted by one of these, the nightly value comes with the row; a file outside that list is asked for.
      size: hit.size, physical: hit.physical, stored: hit.stored_all_versions ?? stored, frees: hit.frees_all_versions ?? frees,
      sources: hit.sources, sourceName: name, ext: hit.ext ?? "", versions: hit.versions, copies: hit.copies, lastSeen: hit.last_seen, firstSeen: hit.first_seen,
      files: 1, deleted: hit.in_latest ? 0 : 1,
    };
  };
  return {
    rows: hits.map(rowOf),
    onVisible: (seen: SearchRow[]) => { sizes.onVisible(seen); folders.onVisible(seen); versions.onVisible(seen); },
  };
}

/** A folder in the Folders list. */
export interface FolderRow {
  id: string;
  item: Item;
  repoName: string;
  loose: boolean;
  physical: Value<number>;
  /** Puts the list in order while the exact figure is still being worked out. */
  rank: number;
  physicalAll: Value<number>;
  reclaimable: Value<number>;
  withCopies?: Value<number>;
  size: number | null;
  sources: number;
  files: number;
  versions: Value<number>;
  deleted: number;
  lastSeen: string | null;
}

export function useFolderRows(repo: string, view: SearchView, hits: readonly FolderHit[], repoName: string) {
  const values = useFolderValues<FolderRow>(repo, view, (row) => ([row.physical, row.physicalAll, row.reclaimable].includes(undefined) ? { path: row.item.path, loose: row.loose } : null));
  const versions = useFolderVersions<FolderRow>(repo, (row) => (!row.loose && row.versions === undefined ? row.item.path : null));
  const rows = hits.map((hit): FolderRow => {
    const later = values.valuesOf(hit.folder, hit.loose);
    return {
      id: `${hit.loose}|${hit.folder}`, item: { repo, path: hit.folder, folder: true, source: hit.source, size: hit.logical, physical: hit.physical }, repoName, loose: hit.loose,
      physical: hit.physical ?? later.physical, rank: hit.physical ?? hit.phys ?? 0, physicalAll: hit.physical_all ?? later.stored, reclaimable: hit.freeable ?? later.frees, withCopies: hit.freeable_with_copies ?? later.withCopies,
      size: hit.logical, sources: hit.sources, files: hit.files, versions: hit.loose ? NOTHING : hit.folder_versions ?? versions.values[hit.folder], deleted: hit.deleted_files, lastSeen: hit.last_seen,
    };
  });
  return { rows, onVisible: (seen: FolderRow[]) => { values.onVisible(seen); versions.onVisible(seen); } };
}

export const bySource = (a: string, b: string): number => folderKey(a).localeCompare(folderKey(b));
