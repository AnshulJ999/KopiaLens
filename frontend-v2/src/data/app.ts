import { queryOptions, useQuery } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { appKey } from "./areas";

export type RepoKind = "kopia" | "server" | "backblaze";

export interface Repo {
  id: string;
  name: string;
  short_name?: string | null;
  kind?: string | null;
  /** Reached through a kopia server, where kopia refuses the reads an index needs. */
  via_server?: boolean;
  demo?: boolean;
  /** The invented repository KopiaLens makes for a first look. */
  sample?: boolean;
  /** Its connection file is in KopiaLens's own folder, where no other app looks. */
  own_connection?: boolean;
  /** Where kopia keeps it; `type` and the fields of `config` are kopia's own names. */
  storage?: { type?: string; config?: { path?: string } };
}

export interface AppState {
  repos: Repo[];
  /** The data folder: whether a newer KopiaLens has used it, and that one's version of it. */
  data?: { newer: boolean; version: number };
  settings: { last_repo?: string; kopialens?: Record<string, unknown>; backblaze?: { collapse_prefixes?: string[] } };
}

export const repoKind = (repo: Repo): RepoKind =>
  repo.kind === "backblaze" ? "backblaze" : repo.via_server ? "server" : "kopia";

/** The kopia repository to use for something that belongs to none: the open one, or the first. `null`: there is only Backblaze. */
export function useKopiaRepo(open: string | undefined): string | null {
  const { data = null } = useQuery({ ...appQuery, select: (s) => { const all = s.repos.filter((r) => repoKind(r) === "kopia"); return (all.find((r) => r.id === open) ?? all[0])?.id ?? null; } });
  return data;
}

/** Asked before anything else: while setup is needed, nothing else loads. */
export const setupQuery = queryOptions({
  queryKey: appKey("setup"),
  queryFn: ({ signal }): Promise<Answer<"/api/onboarding/state", "get">> => api.get("/api/onboarding/state", { signal }),
  staleTime: Infinity,
});

export const appQuery = queryOptions({
  queryKey: appKey("repos"),
  queryFn: ({ signal }) => api.get("/api/repos", { signal }) as Promise<AppState>,
});
