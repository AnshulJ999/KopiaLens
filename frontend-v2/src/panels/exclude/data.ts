import { keepPreviousData, queryOptions } from "@tanstack/react-query";
import { api, isAbort } from "@/api/client";
import type { Answer } from "@/api/schema";
import { repoKey } from "@/data/areas";
import { queryClient } from "@/data/client";
import { separatorOf } from "@/format/paths";

export type Targets = Answer<"/api/policies/exclusion-targets", "post">;
/** A policy that can take the rule. */
export type Target = Targets["targets"][number];
export type Price = Answer<"/api/policies/price", "post">["results"][number];

/** What a rule matches: the item (or a folder above it), its name, its type, names like it, or a pattern typed by hand. */
export type Shape = "exact" | "parent" | "name" | "extension" | "similar" | "custom";
export type Where = "any" | "here" | "under";
export interface Rule {
  shape: Shape;
  /** Folders up from the item: the one that is excluded, or the one the rule holds under. */
  level: number;
  where: Where;
  /** The pattern for names like it; the suggested one when empty. */
  leaf: string;
}
export interface Thing {
  path: string;
  folder: boolean;
  source: string | null;
}
export interface PolicyWrite {
  target: string;
  add: string[];
}

export const EXACT: Rule = { shape: "exact", level: 0, where: "any", leaf: "" };
/** The shapes that are part of Pro. */
export const isSmart = (shape: Shape): boolean => shape === "name" || shape === "extension" || shape === "similar";

const PREVIEWED = 5000;
const AT_ONCE = 3;
const PRICED_AT_ONCE = 30;

/** Panels that have read the policies from kopia since they were opened; later questions use that copy. */
const fresh = new Set<number>();

export interface Found extends Targets {
  /** The rule's shape was picked so that it reaches every backup. */
  picked: boolean;
}

async function findTargets(repo: string, thing: Thing, rule: Rule, suggest: boolean, opened: number, signal: AbortSignal): Promise<Found> {
  const body = {
    repo, path: thing.path, source: thing.source, is_folder: thing.folder, shape: rule.shape === "custom" ? "exact" : rule.shape, level: rule.level, where: rule.where,
    leaf: rule.shape === "similar" && rule.leaf ? rule.leaf : null,
  };
  const found = await api.post("/api/policies/exclusion-targets", { ...body, refresh: !fresh.has(opened), suggest }, { signal });
  fresh.add(opened);
  const { smart_shape: better } = found;
  if (!suggest || !better || better === found.shape) return { ...found, picked: false };
  const again = await api.post("/api/policies/exclusion-targets", { ...body, shape: better, level: 0, where: "any", refresh: false, suggest: false }, { signal });
  return { ...again, picked: true };
}

export const targetsQuery = (repo: string, thing: Thing, rule: Rule, suggest: boolean, opened: number) => queryOptions({
  queryKey: repoKey("policies", repo, "exclude", opened, thing, rule, suggest),
  queryFn: ({ signal }) => findTargets(repo, thing, rule, suggest, opened, signal),
  placeholderData: keepPreviousData,
});

export type FoundOrNot = { found: Found } | { error: string };

/** The same for many items, a few at a time. What is known so far shows while the rest is asked for. */
export const manyTargetsQuery = (repo: string, things: readonly Thing[], shape: Shape, where: Where, suggest: boolean, opened: number) => queryOptions({
  queryKey: repoKey("policies", repo, "exclude-many", opened, things, shape, where, suggest),
  queryFn: async ({ signal, queryKey }): Promise<(FoundOrNot | null)[]> => {
    const all = things.map((): FoundOrNot | null => null);
    const look = async (i: number) => {
      const thing = things[i];
      if (!thing) return;
      const own: Shape = shape === "extension" && thing.folder ? "exact" : shape;
      const scoped = isSmart(own) && !(where === "here" && own === "name") ? where : "any";
      try {
        all[i] = { found: await findTargets(repo, thing, { shape: own, where: scoped, level: scoped === "under" ? 1 : 0, leaf: "" }, suggest, opened, signal) };
      } catch (error) {
        if (isAbort(error)) throw error;
        all[i] = { error: (error as Error).message };
      }
      queryClient.setQueryData(queryKey, [...all]);
    };
    await look(0); // reads the policies once, for all of them
    let next = 1;
    const work = async () => { while (next < things.length) await look(next++); };
    await Promise.all(Array.from({ length: AT_ONCE }, work));
    return [...all];
  },
  staleTime: Infinity,
});

/** What a policy's new rules would leave out, taken together; the first files of it, the biggest first. */
export interface Priced {
  files: number;
  bytes: number;
  examples: { path: string; size: number }[];
  /** How many there are, where the examples are only the first. */
  matches: number;
  /** Every file it matches is among the examples. */
  isWhole: boolean;
  negated: boolean;
  error: string | null;
}

export const priceQuery = (repo: string, target: string, patterns: readonly string[], examples: boolean) => queryOptions({
  queryKey: repoKey("policies", repo, "exclude-price", target, patterns, examples),
  queryFn: async ({ signal }): Promise<Priced> => {
    const results: Price[] = [];
    for (let i = 0; i < patterns.length; i += PRICED_AT_ONCE) {
      const answer = await api.post("/api/policies/price", { repo, target, patterns: patterns.slice(i, i + PRICED_AT_ONCE), limit: examples ? PREVIEWED : 0 }, { signal });
      results.push(...answer.results);
    }
    const sum = (of: (r: Price) => number) => results.reduce((all, r) => all + of(r), 0);
    const found = results.flatMap((r) => r.examples);
    const files = sum((r) => r.files);
    return {
      files, bytes: sum((r) => r.bytes), examples: results.length > 1 ? found.toSorted((a, b) => b.size - a.size) : found, matches: sum((r) => r.total_examples),
      isWhole: !results.some((r) => r.capped) && found.length >= files, negated: results.some((r) => r.negated), error: results.find((r) => r.error)?.error ?? null,
    };
  },
});

export const diffQuery = (repo: string, { target, add }: PolicyWrite) => queryOptions({
  queryKey: repoKey("policies", repo, "exclude-diff", target, add),
  queryFn: ({ signal }) => api.post("/api/policies/diff", { repo, target, changes: { add, remove: [] }, price: false }, { signal }),
});

/** Ready-made rules for a file or folder, each with the policy it would go to. */
export const variantsQuery = (repo: string, thing: Thing) => queryOptions({
  queryKey: repoKey("policies", repo, "exclude-variants", thing),
  queryFn: async ({ signal }) => (await api.post("/api/policies/exclusion-variants", { repo, path: thing.path, source: thing.source, is_folder: thing.folder }, { signal })).variants,
});

/** Folders deepest first, then a computer's policy, Global last: no write may change what the next one inherits. */
export function inWriteOrder<T extends { target: string }>(writes: readonly T[]): T[] {
  const depth = (target: string): number => {
    if (target === "global") return 2;
    if (!target.includes(":")) return 1;
    const folder = target.slice(target.indexOf(":") + 1);
    return -folder.split(separatorOf(folder)).length;
  };
  return writes.toSorted((a, b) => depth(a.target) - depth(b.target));
}

/** The sources that would still back it up once these policies have the rule. */
export const stillBackedUp = ({ sources }: Targets, ticked: readonly Target[]): Targets["sources"] =>
  sources.filter((s, i) => !s.already_excluded && !ticked.some((t) => t.covers[i]?.matches));

/** A rule as something to search for: without stars and escapes, and with the path's own separators. */
export function searchText(pattern: string, path: string): string {
  const plain = pattern.replace(/\*\*/g, "").replace(/^\//, "").replace(/^\*/, "").replace(/\\(.)/g, "$1");
  return separatorOf(path) === "/" ? plain : plain.replaceAll("/", "\\");
}
