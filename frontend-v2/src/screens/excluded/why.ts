import { folderOf } from "@/data/owners";
import { say } from "@/text/text";
import type { Pill } from "@/ui/table/columns";
import type { Reasons } from "./data";
import type { Row } from "./table";

/**
 * For what reason something isn't in a backup, and nothing else: how much is missing and whether it is new or changed stand
 * in columns of their own. "status": a click on the status says it, "rule": the main reason has a column too.
 */
export type WhyLook = "status" | "rule";

type Named = Readonly<{ kind: Reasons["reasons"][number]["kind"]; rule: string | null }>;

/** Where a rule stands: a repository, and the policy to open there. An ignore file is no policy. */
export interface Place { repo: string; name: string; policy: string | null; file: string | null }

export const inWords = ({ kind, rule }: Named): string => (kind === "rule" ? rule ?? say({ key: "excluded:why.left_out" }) : say({ key: `excluded:reasonFull.${kind}` }));

/** The one reason of a file; null where nothing keeps it out. */
export function ofFile({ rule, limit, state }: Row): Named | null {
  if (limit) return { kind: limit, rule: null };
  if (rule || state === "left_out") return { kind: "rule", rule };
  return state === "missed" || state === "nowhere" ? { kind: state, rule: null } : null;
}

const OPEN = ["missed", "left_out", "nowhere", "new", "changed"] as const;
/** Whether there is something to say about it: not all of it is in a backup as it is now. */
export const isExplained = (row: Row): boolean => (row.folder ? OPEN.some((state) => (row.states?.[state]?.[0] ?? 0) > 0) : ofFile(row) !== null || row.state === "new" || row.state === "changed");

/** The main reason, for the column. Of a whole drive one rule out of a hundred says little, so it only says how many. */
export function mainReason(row: Row): Pill[] {
  const count = row.reasons?.count ?? 0;
  if (row.status === "drive" && count > 1) return [{ label: say({ key: "excluded:reason.count", values: { count } }), tone: "neutral", as: "text" }];
  const first = row.folder ? row.reasons?.top[0] : ofFile(row);
  if (!first) return [];
  if (first.kind === "rule") return first.rule ? [{ label: first.rule, tone: "neutral", as: "code", tip: first.rule }] : [{ label: say({ key: "excluded:why.left_out" }), tone: "neutral", as: "text" }];
  return [{ label: say({ key: `excluded:reason.${first.kind}` }), tone: "neutral", as: "text" }];
}
/** "6 more" */
export function moreReasons(row: Row): string | null {
  const count = row.reasons?.count ?? 0;
  return row.folder && row.status !== "drive" && count > 1 ? say({ key: "excluded:reason.more", values: { count: count - 1 } }) : null;
}

/** Each place a rule stands in, once. */
export function placesOf(repos: Reasons["reasons"][number]["repos"]): Place[] {
  const places = repos.flatMap(({ repo, sources }): Place[] => sources.flatMap(({ why }) => {
    if (!why) return [];
    const isPolicy = why.kind !== "ignore_file";
    const target = why.owner === "(global)" ? "global" : why.owner;
    return [{ repo, name: !isPolicy ? why.anchor : target === "global" ? say({ key: "exclude:global" }) : folderOf(target), policy: isPolicy ? target : null, file: isPolicy ? null : why.name }];
  }));
  return places.filter((p, i) => places.findIndex((q) => q.repo === p.repo && q.name === p.name && q.file === p.file) === i);
}
