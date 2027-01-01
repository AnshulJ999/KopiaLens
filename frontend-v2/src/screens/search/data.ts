import { keepPreviousData, queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import type { TypedSearch } from "@/api/shapes";
import { repoKey } from "@/data/areas";

/** Stands for every kopia repository in the source list. */
export const EVERY_REPO = "*REPOS*";

/** What Search's address can say. Text fields hold what was typed; empty means the filter is off. */
export const SEARCH = {
  q: "", source: "", deleted: false, big: false, ext: "", hide: "", minGb: "", maxGb: "", from: "", to: "", versions: "", shared: "",
  folderGb: "", folderFiles: "", page: 1, view: "",
};
export type SearchView = typeof SEARCH;

export const KINDS = ["files", "folders", "both"] as const;
export type Kind = (typeof KINDS)[number];
export const FOLDER_MODES = ["deepest", "nested", "own"] as const;
export type FolderMode = (typeof FOLDER_MODES)[number];

export type FileHit = Answer<"/api/search", "get">["results"][number];
export type MixedHit = Answer<"/api/search/mixed", "get">["results"][number];
export type FolderHit = Answer<"/api/search/group-by-folder", "get">["rows"][number];
export type OldVersion = Answer<"/api/prune/outliers", "get">["rows"][number];

const DAY = 86_400_000;
const number = (text: string): number | undefined => (Number(text) > 0 ? Number(text) : undefined);

/** Which files a search is about, as every search route takes it. */
export interface Filters {
  view: SearchView;
  /** Only files first backed up in this many days. */
  recent: string;
  dedupe: boolean;
  dedupeBy: string;
  /** What several words beside each other mean: "any" order, or "together" as one text. */
  words: string;
}

/** What was understood of a text, and which text that was. */
export type TypedFor = TypedSearch & { q: string };
const typedFor = (q: string, typed: TypedSearch | null): TypedFor | undefined => (typed ? { ...typed, q } : undefined);

type FileFilters = Pick<Filters, "view" | "recent" | "words">;
const shared = ({ view: v, recent, words }: FileFilters) => ({
  q: v.q, words, deleted_only: v.deleted, over_gb: v.big ? 1 : 0, source: v.source && v.source !== EVERY_REPO ? v.source : undefined,
  ext: v.ext || undefined, ext_exclude: v.hide || undefined, date_from: v.from || undefined, date_to: v.to || undefined,
  min_versions: number(v.versions), shared_min: number(v.shared),
  first_from: number(recent) ? new Date(Date.now() - Number(recent) * DAY).toISOString().slice(0, 10) : undefined,
});

export const filterQuery = ({ dedupe, dedupeBy, ...rest }: Filters) => ({
  ...shared(rest), min_gb: number(rest.view.minGb), max_gb: number(rest.view.maxGb), ...(dedupe && { dedupe: true, dedupe_by: dedupeBy }),
});
/** The same files for a folder list, where `min_gb` is the least a folder has to take. */
export const filesInFolders = (of: FileFilters) => ({ ...shared(of), file_min_gb: number(of.view.minGb), file_max_gb: number(of.view.maxGb) });

export interface FolderChoice {
  depth: number;
  minDepth: number;
  loose: boolean;
  mode: FolderMode;
}

export interface Ask extends Filters {
  kind: Kind;
  sort: string;
  descending: boolean;
  limit: number;
  offset: number;
  folders: FolderChoice;
}

/** A page of any of the three lists, brought to one shape. */
export interface Page {
  hits: readonly (MixedHit | FileHit)[];
  /** Files that match, over all pages. */
  total: number;
  folders: number;
  /** Repositories that were searched, and those that couldn't be. */
  searched?: string[];
  skipped?: string[];
  /** How far the pages go when several repositories are searched. */
  reach?: number;
  /** The nightly list the order needs isn't there yet, so it is by Physical. */
  unranked: boolean;
  typed: TypedFor | undefined;
}

export const searchQuery = (repo: string, ask: Ask) => queryOptions({
  queryKey: repoKey("search", repo, ask),
  queryFn: async ({ signal }): Promise<Page> => {
    const { sort, descending, limit, offset, kind, folders, view } = ask;
    const query = { ...filterQuery(ask), sort, dir: descending ? "desc" : "asc", limit, offset };
    if (view.source === EVERY_REPO) {
      const { results, total, searched, skipped, max_depth, typed } = await api.get("/api/search/all-repos", { query, signal });
      return { hits: results, total, folders: 0, searched, skipped: skipped.map((s) => s.repo), reach: max_depth, unranked: false, typed: typedFor(view.q, typed) };
    }
    if (kind === "both") {
      const { results, total, folders: count, typed } = await api.get("/api/search/mixed", {
        query: {
          ...query, repo, depth: folders.depth, min_depth: folders.minDepth, loose: folders.loose, mode: folders.mode,
          folder_min_gb: number(view.folderGb), folder_min_files: number(view.folderFiles),
        },
        signal,
      });
      return { hits: results, total, folders: count, unranked: false, typed: typedFor(view.q, typed) };
    }
    const { results, total, ranked, typed } = await api.get("/api/search", { query: { ...query, repo }, signal });
    return { hits: results, total, folders: 0, unranked: !!ranked?.kind && !ranked.available, typed: typedFor(view.q, typed) };
  },
  placeholderData: keepPreviousData,
});

export const foldersQuery = (repo: string, { view, recent, folders, words }: Ask) => queryOptions({
  queryKey: repoKey("search", repo, "folders", view, recent, folders, words),
  queryFn: async ({ signal }) => {
    const { typed, ...answer } = await api.get("/api/search/group-by-folder", {
    query: {
      repo, ...filesInFolders({ view, recent, words }), min_gb: number(view.folderGb), min_files: number(view.folderFiles), depth: folders.depth, min_depth: folders.minDepth, loose: folders.loose, mode: folders.mode,
      sort: "physical", direction: "desc", limit: 500,
    },
    signal,
    });
    return { ...answer, typed: typedFor(view.q, typed) };
  },
  placeholderData: keepPreviousData,
});

export const oldVersionsQuery = (repo: string) => queryOptions({
  queryKey: repoKey("search", repo, "old-versions"),
  queryFn: ({ signal }) => api.get("/api/prune/outliers", { query: { repo, limit: 500 }, signal }),
});
