import { keepPreviousData, queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { repoKey } from "./areas";

export type Overview = Answer<"/api/policies/overview", "get">;
export type PolicyDetail = Answer<"/api/policies/detail", "get">;
export type RulePrice = Answer<"/api/policies/price", "post">["results"][number];
export type PolicyDiff = Answer<"/api/policies/diff", "post">;
export type FieldChange = PolicyDiff["field_changes"][number];

/** What is to change in a policy, as every route takes it. A field set to null goes back to being inherited. */
export interface PolicyChanges {
  add: readonly string[];
  remove: readonly string[];
  delete_policy: boolean;
  fields: Readonly<Record<string, unknown>>;
  /** The whole list in its new order, when that isn't the stored one with the new rules at the end. */
  order: readonly string[] | null;
}
const asked = ({ add, remove, order, fields, ...rest }: PolicyChanges) => ({ ...rest, add: [...add], remove: [...remove], fields: { ...fields }, order: order && [...order] });

/** The policy every source gets its settings from. */
export const GLOBAL = "global";
/** The server writes it as "(global)" where it stands among others. */
export const targetOf = (key: string): string => (key === "(global)" ? GLOBAL : key);

export const overviewQuery = (repo: string) => queryOptions({
  queryKey: repoKey("policies", repo),
  queryFn: ({ signal }) => api.get("/api/policies/overview", { query: { repo }, signal }),
});
export const policyQuery = (repo: string, target: string) => queryOptions({
  queryKey: repoKey("policies", repo, "detail", target),
  queryFn: ({ signal }) => api.get("/api/policies/detail", { query: { repo, target }, signal }),
});
/** Every setting a policy has, and what this computer is called. */
export const fieldsQuery = (repo: string) => queryOptions({
  queryKey: repoKey("policies", repo, "fields"),
  queryFn: ({ signal }) => api.get("/api/policies/meta", { query: { repo }, signal }),
});
/** The values that would be in effect after the changes, and where each comes from. */
export const resolvedQuery = (repo: string, target: string, changes: PolicyChanges) => queryOptions({
  queryKey: repoKey("policies", repo, "resolved", target, changes),
  queryFn: ({ signal }) => api.post("/api/policies/resolve", {
    repo, target, changes: { ...asked(changes), delete_policy: false }, impact: Object.keys(changes.fields).some((path) => path.startsWith("retention.")),
  }, { signal }),
  // Another policy's values never stand in for this one's.
  placeholderData: (before, query) => (query?.queryKey[3] === target ? before : undefined),
});
export const changesQuery = (repo: string, target: string, changes: PolicyChanges) => queryOptions({
  queryKey: repoKey("policies", repo, "changes", target, changes),
  queryFn: ({ signal }) => api.post("/api/policies/diff", { repo, target, changes: asked(changes) }, { signal }),
  staleTime: 0,
  gcTime: 0,
});

/** What each rule keeps out, as the nightly index worked it out. */
export const storedPricesQuery = (repo: string, target: string) => queryOptions({
  queryKey: repoKey("policies", repo, "stored-prices", target),
  queryFn: ({ signal }) => api.get("/api/policies/stored-prices", { query: { repo, target }, signal }),
});
/** The same worked out now. */
export const rulePricesQuery = (repo: string, target: string, patterns: readonly string[]) => queryOptions({
  queryKey: repoKey("policies", repo, "prices", target, patterns),
  queryFn: async ({ signal }) => (await api.post("/api/policies/price", { repo, target, patterns: [...patterns], limit: 2 }, { signal })).results,
});
/** Ignore files kopia reads in the folders a policy covers; Global covers them all. */
export const ignoreFilesQuery = (repo: string, target: string) => queryOptions({
  queryKey: repoKey("policies", repo, "ignore-files", target),
  queryFn: ({ signal }) => api.get("/api/policies/ignore-files", { query: { repo, target: target === GLOBAL ? undefined : target }, signal }),
});

/** What one rule matches: on disk now, or among the backed-up files. */
export const matchesQuery = (repo: string, ask: { target: string; pattern: string; mode: "disk" | "index"; source: string | null; rules: readonly string[] | null }) => queryOptions({
  queryKey: repoKey("policies", repo, "matches", ask),
  queryFn: ({ signal }) => api.post("/api/policies/preview", { repo, ...ask, rules: ask.rules && [...ask.rules], limit: 500 }, { signal }),
});

export const severalQuery = (repo: string, targets: readonly string[], fields: Readonly<Record<string, unknown>>) => queryOptions({
  queryKey: repoKey("policies", repo, "several", targets, fields),
  queryFn: async ({ signal }) => (await api.post("/api/policies/multi-plan", { repo, targets: [...targets], fields: { ...fields } }, { signal })).plans,
  placeholderData: keepPreviousData,
});

export const backupsQuery = (repo: string) => queryOptions({
  queryKey: repoKey("policies", repo, "backups"),
  queryFn: async ({ signal }) => (await api.get("/api/policies/backups", { query: { repo }, signal })).backups,
  staleTime: 0,
});
/** The policies in a backup; null when the file can't be read as such. */
export const backupQuery = (repo: string, name: string) => queryOptions({
  queryKey: repoKey("policies", repo, "backup", name),
  queryFn: async ({ signal }): Promise<{ target: string; rules: string[] }[] | null> => {
    const { content } = await api.get("/api/policies/backup-file", { query: { repo, name }, signal });
    try {
      const all: unknown = JSON.parse(content);
      if (typeof all !== "object" || all === null || Array.isArray(all)) return null;
      return Object.entries(all as Record<string, { files?: { ignore?: string[] } } | null>).map(([target, policy]) => ({ target: targetOf(target), rules: policy?.files?.ignore ?? [] }));
    } catch {
      return null;
    }
  },
});
export const restoreCommandQuery = (repo: string, name: string, mode: "merge" | "mirror") => queryOptions({
  queryKey: repoKey("policies", repo, "restore-command", name, mode),
  queryFn: ({ signal }) => api.get("/api/policies/restore-cmd", { query: { repo, name, mode }, signal }),
});
