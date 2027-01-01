import { api } from "@/api/client";
import { repoKey } from "@/data/areas";
import { type Filled, useFill } from "@/data/fill";
import { NOT_YET, type Value } from "@/ui/table/columns";
import type { Extras, TreeRow } from "./rows";

const FILES_AT_ONCE = 60;
const FOLDERS_AT_ONCE = 100;

const known = (value: number | null | undefined): Value<number> => value ?? NOT_YET;

/** How many states a folder has had, for the folders on screen: one request for all of them. */
export function useFolderVersions<Row>(repo: string, folderOf: (row: Row) => string | null) {
  return useFill<Row, number>({
    key: repoKey("rowValues", repo, "folder-versions"),
    idOf: (row) => folderOf(row) ?? "",
    needs: (row) => folderOf(row) !== null,
    batch: FOLDERS_AT_ONCE,
    ask: async (rows, signal) => (await api.fill.post("/api/search/folder-versions", { repo, folders: rows.map((r) => folderOf(r) ?? "") }, { signal })).versions,
  });
}

/**
 * Every version's space, what deleting gives back and how many sources hold it, for the rows on
 * screen. Files go in one request; a folder takes seconds, so they go one at a time.
 */
export function useExtras(repo: string, source: string | null) {
  const files = useFill<TreeRow, Extras>({
    key: repoKey("rowValues", repo, "tree-files", source),
    idOf: (row) => row.item.path,
    needs: (row) => !row.item.folder,
    batch: FILES_AT_ONCE,
    ask: async (rows, signal) => {
      const paths = rows.map((r) => r.item.path);
      const holders = source ? null : (await api.fill.post("/api/tree/holders", { repo, full_paths: paths }, { signal })).paths;
      const heldBy = (path: string) => (source ? [source] : (holders?.[path] ?? []).map((h) => h.source));
      const wanted = paths.flatMap((path) => heldBy(path).slice(0, 1).map((first) => ({ source: first, full_path: path })));
      const answer = wanted.length ? await api.fill.post("/api/search/versions", { repo, rows: wanted }, { signal }) : { rows: [] };
      return Object.fromEntries(answer.rows.map((r) => [r.full_path, { physicalAll: known(r.stored), reclaimable: known(r.frees), sources: heldBy(r.full_path).length }]));
    },
  });
  const folders = useFill<TreeRow, Extras>({
    key: repoKey("rowValues", repo, "tree-folders", source),
    idOf: (row) => row.item.path,
    needs: (row) => row.item.folder,
    batch: 1,
    ask: async ([row], signal) => {
      if (!row) return {};
      const { path } = row.item;
      const { physical_all, freeable, freeable_with_copies } = await api.fill.post("/api/search/folder-values", { repo, folder: path, ...(source && { source }) }, { signal });
      return { [path]: { physicalAll: physical_all, reclaimable: freeable, withCopies: freeable_with_copies } };
    },
  });
  const extrasOf = (path: string, folder: boolean): Extras => {
    const value: Filled<Extras> | undefined = (folder ? folders : files).values[path];
    return typeof value === "object" ? value : { physicalAll: value, reclaimable: value, sources: folder ? null : value };
  };
  return { extrasOf, onVisible: (rows: TreeRow[]) => { files.onVisible(rows); folders.onVisible(rows); } };
}
