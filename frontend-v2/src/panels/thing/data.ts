import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { repoKey } from "@/data/areas";

type Found<T> = Extract<T, { found: true }>;
export type FileFacts = Found<Answer<"/api/search/detail", "get">>;
export type Breakdown = Found<Answer<"/api/search/breakdown", "get">>;
export type FileVersion = Answer<"/api/search/versions", "get">["versions"][number];
export type FolderFacts = Answer<"/api/folder/summary", "get">;
export type FolderEntry = Answer<"/api/folder/contents", "get">["rows"][number];
export type PathRules = Answer<"/api/policies/path-status", "get">;

export interface FileAt {
  repo: string;
  source: string;
  path: string;
}
export interface FolderAt {
  repo: string;
  /** Null for the folder in every backup that has it. */
  source: string | null;
  path: string;
}

const query = ({ repo, source, path }: FileAt) => ({ repo, source, full_path: path });

export const fileQuery = (at: FileAt) => queryOptions({
  queryKey: repoKey("file", at.repo, "facts", at.source, at.path),
  queryFn: ({ signal }) => api.get("/api/search/detail", { query: query(at), signal }),
});
export const versionsQuery = (at: FileAt) => queryOptions({
  queryKey: repoKey("file", at.repo, "versions", at.source, at.path),
  queryFn: ({ signal }) => api.get("/api/search/versions", { query: query(at), signal }),
});
/** The snapshots that hold a file. Free gets them without their ids. */
export const holdingQuery = (at: FileAt) => queryOptions({
  queryKey: repoKey("snapshots", at.repo, "holding", at.source, at.path),
  queryFn: async ({ signal }) => {
    const { items, commands, unknown = 0 } = await api.get("/api/actions/purge-plan", { query: query(at), signal });
    return { snapshots: items.map((item, i) => ({ ...item, command: (commands[i] ?? []).join(" ") })), unknown };
  },
});
/** A second pass over the same pieces, so it comes after the figures and behind everything that was clicked. */
export const breakdownQuery = (at: FileAt) => queryOptions({
  queryKey: repoKey("file", at.repo, "breakdown", at.source, at.path),
  queryFn: ({ signal }) => api.fill.get("/api/search/breakdown", { query: query(at), signal }),
});

export const folderQuery = ({ repo, source, path }: FolderAt) => queryOptions({
  queryKey: repoKey("folder", repo, "facts", source, path),
  queryFn: ({ signal }) => api.get("/api/folder/summary", { query: { repo, prefix: path, source }, signal }),
});
/** The exact figures, over every version. They take a walk through its pieces. */
export const folderSpaceQuery = ({ repo, source, path }: FolderAt) => queryOptions({
  queryKey: repoKey("folder", repo, "space", source, path),
  queryFn: ({ signal }) => api.post("/api/folder/detail", { repo, prefix: path, source }, { signal }),
});
export const folderVersionsQuery = ({ repo, source, path }: FolderAt) => queryOptions({
  queryKey: repoKey("folder", repo, "versions", source, path),
  queryFn: ({ signal }) => api.get("/api/folder/versions", { query: { repo, prefix: path, source }, signal }),
});
export const contentsQuery = ({ repo, source, path }: FolderAt) => queryOptions({
  queryKey: repoKey("folder", repo, "contents", source, path),
  queryFn: async ({ signal }) => (await api.get("/api/folder/contents", { query: { repo, prefix: path, source }, signal })).rows,
});
export const folderPolicyQuery = (repo: string, source: string, path: string) => queryOptions({
  queryKey: repoKey("policies", repo, "folder", source, path),
  queryFn: async ({ signal }) => (await api.get("/api/folder/policy", { query: { repo, source, prefix: path }, signal })).policy,
  enabled: source !== "",
});

/** Which rules reach a path, and whether one leaves it out. */
export const rulesQuery = (repo: string, source: string, path: string, folder: boolean) => queryOptions({
  queryKey: repoKey("policies", repo, "path", source, path, folder),
  queryFn: ({ signal }) => api.get("/api/policies/path-status", { query: { repo, source, path, is_folder: folder }, signal }),
  enabled: source !== "",
});
export const onDiskQuery = ({ repo, source, path }: FileAt) => queryOptions({
  queryKey: repoKey("file", repo, "disk", source, path),
  queryFn: ({ signal }) => api.get("/api/path/disk", { query: { source, path }, signal }),
  staleTime: 0,
});
export const inBackblazeQuery = (path: string, on: boolean) => queryOptions({
  queryKey: repoKey("backblaze", "bz", "path", path),
  queryFn: ({ signal }) => api.get("/api/backblaze/path-status", { query: { path }, signal }),
  enabled: on,
});

/** Removing every copy of these together: what it frees counts shared pieces once. */
export const filesTogetherQuery = (repo: string, files: readonly { source: string; path: string }[]) => queryOptions({
  queryKey: repoKey("file", repo, "together", files),
  queryFn: ({ signal }) => api.post("/api/actions/batch-detail", { repo, files: files.map((f) => ({ source: f.source, full_path: f.path })), all_versions: true }, { signal }),
  enabled: files.length > 0,
});
