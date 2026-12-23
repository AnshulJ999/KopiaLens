import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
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
  /** Where kopia keeps it; `type` and the fields of `config` are kopia's own names. */
  storage?: { type?: string; config?: { path?: string } };
}

export interface AppState {
  repos: Repo[];
  settings: { last_repo?: string; kopialens?: Record<string, unknown>; backblaze?: { collapse_prefixes?: string[] } };
}

export interface SetupState {
  needed: boolean;
  setup_unlocked: boolean;
  setup_skipped: boolean;
}

export const repoKind = (repo: Repo): RepoKind =>
  repo.kind === "backblaze" ? "backblaze" : repo.via_server ? "server" : "kopia";

/** Asked before anything else: while setup is needed, nothing else loads. */
export const setupQuery = queryOptions({
  queryKey: appKey("setup"),
  queryFn: ({ signal }) => api.get("/api/onboarding/state", { signal }) as Promise<SetupState>,
  staleTime: Infinity,
});

export const appQuery = queryOptions({
  queryKey: appKey("repos"),
  queryFn: ({ signal }) => api.get("/api/repos", { signal }) as Promise<AppState>,
});
