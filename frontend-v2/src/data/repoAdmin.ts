import { queryOptions } from "@tanstack/react-query";
import { api, ApiError } from "@/api/client";
import type { Answer, Body } from "@/api/schema";
import * as format from "@/format/format";
import { i18next } from "@/text/i18n";
import { ask } from "@/ui/confirm/confirm";
import { appQuery, type Repo } from "./app";
import { appKey } from "./areas";
import { queryClient } from "./client";
import { freshnessQuery } from "./freshness";

type Config = Record<string, unknown>;
const part = (value: unknown): string => (typeof value === "string" ? value : "");

/** Where a repository is kept, from kopia's own fields for its kind of storage. */
export function whereOf(type: string, config: Config = {}): string {
  const at = (name: string) => part(config[name]);
  const joined = (...names: string[]) => names.map(at).filter(Boolean).join("/");
  switch (type) {
    case "filesystem": return at("path");
    case "sftp": return at("host") + (at("path") ? `:${at("path")}` : "");
    case "s3": case "b2": case "gcs": return joined("bucket", "prefix");
    case "azureBlob": return joined("container", "prefix");
    case "webdav": case "server": return at("url");
    case "rclone": return at("remotePath");
    case "gdrive": return at("folderID");
    default: return "";
  }
}

const STORAGE = ["filesystem", "sftp", "s3", "b2", "gcs", "azureBlob", "webdav", "rclone", "gdrive", "server"] as const;
/** kopia's kinds of storage, in a word or two. */
export function storageName(type: string | undefined): string {
  const known = STORAGE.find((s) => s === type);
  return i18next.t(`shell:storage.${known ?? "unknown"}`);
}

export type FoundBackblaze = Answer<"/api/setup/backblaze", "get">;
/** Backblaze on this computer, or in the folder that was named. */
export const foundBackblazeQuery = queryOptions({ queryKey: appKey("repo-admin", "backblaze"), queryFn: ({ signal }) => api.get("/api/setup/backblaze", { signal }), retry: false });
export const kopiaProgramQuery = queryOptions({ queryKey: appKey("repo-admin", "kopia"), queryFn: ({ signal }) => api.get("/api/setup/kopia", { signal }) });
export type Provider = Answer<"/api/setup/providers", "get">["providers"][number];
export const providersQuery = queryOptions({ queryKey: appKey("repo-admin", "providers"), queryFn: ({ signal }) => api.get("/api/setup/providers", { signal }) });
export type FoundConnection = Answer<"/api/setup/detect-configs", "get">["configs"][number];
export const connectionsQuery = queryOptions({ queryKey: appKey("repo-admin", "connections"), queryFn: ({ signal }) => api.get("/api/setup/detect-configs", { query: { folders: false }, signal }), staleTime: 0 });
/** Repositories in the folders attached to a container. A big or sleeping share takes its time, so nothing waits for it. */
export const attachedQuery = queryOptions({ queryKey: appKey("repo-admin", "attached"), queryFn: ({ signal }) => api.get("/api/setup/detect-folders", { signal }), retry: false });
/** What a repository just added holds, and how long its first index will take. */
export const contentsQuery = (repo: string) => queryOptions({
  queryKey: appKey("repo-admin", "contents", repo),
  queryFn: ({ signal }) => api.get("/api/setup/repos/{repo}/summary", { path: { repo }, signal }),
  retry: false,
});

export async function reloadRepos(): Promise<void> {
  await Promise.all([
    queryClient.invalidateQueries({ queryKey: appQuery.queryKey }),
    queryClient.invalidateQueries({ queryKey: freshnessQuery.queryKey }),
    queryClient.invalidateQueries({ queryKey: appKey("repo-admin") }),
  ]);
}

export async function addBackblaze(index = true): Promise<Repo> {
  const { repo } = await api.post("/api/setup/backblaze", { index });
  await reloadRepos();
  return repo;
}

type Added = { repo: Repo };
/**
 * Adds a repository. One that KopiaLens has already is only added again when the user says so; null
 * when they don't.
 */
async function addOnce<B extends object>(send: (body: B) => Promise<Added>, body: B): Promise<Repo | null> {
  try {
    return (await send(body)).repo;
  } catch (error) {
    if (!(error instanceof ApiError) || error.status !== 409 || !error.data.duplicate_of) throw error;
    const again = await ask({ title: i18next.t("connect:again.title"), body: i18next.t("connect:again.body", { name: part(error.data.duplicate_name) }), confirm: i18next.t("connect:again.confirm") });
    return again ? (await send({ ...body, allow_duplicate: true })).repo : null;
  } finally {
    void reloadRepos();
  }
}
export const attach = (body: Body<"/api/setup/attach", "post">) => addOnce((b) => api.post("/api/setup/attach", b as typeof body), body as object as Record<string, unknown>);
export const connect = (how: "connect" | "create", body: Record<string, unknown>) => addOnce((b: Record<string, unknown>) => api.post(`/api/setup/${how}` as "/api/setup/connect", b as object as Body<"/api/setup/connect", "post">), body);

export const saveRepo = (repo: string, change: { name?: string; short_name?: string; counts_as_backup?: boolean }): Promise<void> =>
  api.patch("/api/setup/repos/{repo}", change, { path: { repo } }).then(reloadRepos);
export const forgetRepo = (repo: string, withConfig: boolean) => api.delete("/api/setup/repos/{repo}", { path: { repo }, query: { confirm: true, delete_config: withConfig } });
export const savePassword = (repo: string, password: string) => api.post("/api/setup/repos/{repo}/unlock", { password }, { path: { repo } });

/** "about 5–12 min": how long something takes, between two numbers of seconds. */
export function timeRange([low = 0, high = 0]: readonly number[]): string {
  if (high < 60) return i18next.t("connect:range.minute");
  const unit = high < 7200 ? 60 : 3600;
  return i18next.t(unit === 60 ? "connect:range.minutes" : "connect:range.hours", { low: Math.max(1, Math.round(low / unit)), high: Math.ceil(high / unit) });
}
export function sizeRange([low = 0, high = 0]: readonly number[]): string {
  const [a, b] = [format.size(low), format.size(high)];
  return a === b ? i18next.t("connect:range.size", { size: a }) : i18next.t("connect:range.sizes", { low: a, high: b });
}
