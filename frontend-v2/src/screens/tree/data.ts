import { keepPreviousData, queryOptions } from "@tanstack/react-query";
import { create } from "zustand";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { changeView } from "@/address/view";
import { repoKey } from "@/data/areas";
import { EVERY_SOURCE } from "@/data/owners";

export type TreeAnswer = Answer<"/api/tree", "get">;
export type TreeChild = TreeAnswer["children"][number];

/** What Tree's address can say. An empty source, snapshot, folder or mode is the usual one. */
export const TREE = { source: "", snapshot: "", folder: "", week: "", mode: "", deleted: false, big: false, ext: "", flat: false };
export type TreeView = typeof TREE;

export const MODES = ["full", "changed", "reclaimable", "all"] as const;
export type Mode = (typeof MODES)[number];

/** One folder's contents, as they were asked for. */
export interface TreeAsk {
  source: string;
  snapshot: string;
  folder: string;
  mode: Mode;
  week: string;
  dedupe: boolean;
  deleted: boolean;
  big: boolean;
  ext: string;
  flat: boolean;
}

export const treeQuery = (repo: string, ask: TreeAsk) => queryOptions({
  queryKey: repoKey("tree", repo, ask),
  queryFn: ({ signal }) => api.get("/api/tree", {
    query: {
      repo, source: ask.source, snapshot_id: ask.snapshot, prefix: ask.folder, mode: ask.mode, dedupe: ask.dedupe, deleted_only: ask.deleted, over_gb: ask.big, flat: ask.flat,
      week: ask.source === EVERY_SOURCE ? ask.week || undefined : undefined, ext: ask.ext || undefined,
    },
    signal,
  }),
  // The folder before stays, dimmed, until the next one is there.
  placeholderData: keepPreviousData,
});

export const snapshotsQuery = (repo: string, source: string) => queryOptions({
  queryKey: repoKey("snapshots", repo, source),
  queryFn: async ({ signal }) => (await api.get("/api/snapshots", { query: { repo, source }, signal })).snapshots,
});

export const openFolder = (repo: string, folder: string): void => changeView(repo, "tree", TREE, { folder }, true);

/** The folders opened in place, by what the tree is of. Kept while other tabs are open. */
export const useOpened = create<Readonly<Record<string, ReadonlySet<string>>>>()(() => ({}));
export const NONE: ReadonlySet<string> = new Set();

export function toggleFolder(tree: string, path: string): void {
  const now = new Set(useOpened.getState()[tree]);
  if (!now.delete(path)) now.add(path);
  useOpened.setState({ [tree]: now });
}
