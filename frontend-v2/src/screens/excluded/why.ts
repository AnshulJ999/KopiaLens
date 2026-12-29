import { folderOf } from "@/data/owners";
import * as format from "@/format/format";
import { say } from "@/text/text";
import type { Branch } from "@/ui/table/columns";
import type { Reasons } from "./data";
import type { Row } from "./table";

/** What isn't in a backup, or not as it is now, the most telling first. */
const OPEN = ["missed", "left_out", "nowhere", "new", "changed"] as const;
/** "left out 3.1 GB · new 20 MB", and where all the files are empty, how many: "missing 3 files" */
const openParts = (states: Row["states"]): string[] =>
  OPEN.flatMap((state) => {
    const [files, bytes] = states?.[state] ?? [0, 0];
    const size = bytes ? format.size(bytes) : say({ key: "files:count", values: { count: files, shown: format.count(files) } });
    return files ? [say({ key: `excluded:part.${state}`, values: { size } })] : [];
  });

/**
 * For what reason something isn't in a backup. How much is missing and whether it is new or changed stand
 * in columns of their own. "rule": the rule itself, "kind": only what sort of reason, "name": beside the
 * name instead of in a column, "today": what a folder is made of.
 */
export type WhyLook = "rule" | "kind" | "name" | "today";

/** Where a rule stands: a repository, and the policy to open there. An ignore file is no policy. */
export interface Place { repo: string; name: string; policy: string | null; file: string | null }

type Reason = NonNullable<Row["reasons"]>["top"][number];

const FITS = 15; // letters that have room beside "+12"
/** The end of a long rule: it says more than its start. */
function shortRule(rule: string): string {
  if (rule.length <= FITS) return rule;
  const parts = rule.split("/");
  let end = parts.at(-1) ?? "";
  for (let i = parts.length - 2; i > 0 && `${parts[i]}/${end}`.length < FITS; i--) end = `${parts[i]}/${end}`;
  // One long name has nothing to leave out before it.
  return end.replace(/[*/]/g, "") ? `…/${end}` : rule;
}

const inWords = ({ kind, rule }: Pick<Reason, "kind" | "rule">): string => (kind === "rule" ? rule ?? say({ key: "excluded:why.left_out" }) : say({ key: `excluded:reason.${kind}` }));
const inFull = ({ kind, rule }: Pick<Reason, "kind" | "rule">): string => (kind === "rule" ? inWords({ kind, rule }) : say({ key: `excluded:reasonFull.${kind}` }));

/** The one reason of a file; null where nothing keeps it out. */
function ofFile({ rule, limit, state }: Row): Pick<Reason, "kind" | "rule"> | null {
  if (limit) return { kind: limit, rule: null };
  if (rule || state === "left_out") return { kind: "rule", rule };
  return state === "missed" || state === "nowhere" ? { kind: state, rule: null } : null;
}

const today = (row: Row): string | null => {
  if (row.folder) return openParts(row.states).slice(0, 2).join(" · ") || null;
  if (row.limit) return say({ key: `excluded:why.${row.limit}` });
  return row.rule ?? (row.state && row.state !== "backed" ? say({ key: `excluded:why.${row.state}` }) : null);
};

/** The column's text. A line below a folder says where its rule stands. */
export function whyLine(row: Row, look: WhyLook): string | null {
  if (row.part) {
    const where = [...new Set(row.part.places.map((p) => p.file ?? p.name))].join(", ");
    return where ? say({ key: "excluded:reason.in", values: { where } }) : null;
  }
  if (look === "today") return today(row);
  const own = row.folder ? null : ofFile(row);
  if (own) return look === "kind" && own.kind === "rule" ? say({ key: "excluded:reason.rules", values: { count: 1 } }) : own.kind === "rule" && own.rule ? shortRule(own.rule) : inWords(own);
  const [first] = row.reasons?.top ?? [];
  if (!row.reasons || !first) return null;
  const { count, rules } = row.reasons;
  if (look === "kind") {
    const others = count - rules;
    const biggest = first.kind === "rule" ? say({ key: "excluded:reason.rules", values: { count: rules } }) : inWords(first);
    const rest = first.kind === "rule" ? others : count - 1;
    return rest ? say({ key: "excluded:reason.more", values: { first: biggest, more: rest } }) : biggest;
  }
  const said = first.kind === "rule" && first.rule ? shortRule(first.rule) : inWords(first);
  return count > 1 ? say({ key: "excluded:reason.more", values: { first: said, more: count - 1 } }) : said;
}

/** Everything the column left out, one reason in a line. */
export function reasonsTip(row: Row, look: WhyLook): string | null {
  if (row.part) return row.part.places.map((p) => `${p.name}${p.file ? ` (${p.file})` : ""}`).join("\n") || null;
  if (look === "today") return openParts(row.states).join(" · ") || today(row);
  const own = row.folder ? null : ofFile(row);
  if (own) return inFull(own);
  if (!row.reasons) return null;
  const { count, top } = row.reasons;
  return [...top.map((r) => `${inFull(r)}: ${format.size(r.bytes)}`), ...(count > top.length ? [say({ key: "excluded:reasonFull.rest", values: { count: count - top.length } })] : [])].join("\n");
}

/** Whether a folder has something to unfold. */
export const canUnfold = ({ folder, states }: Row): boolean => folder && openParts(states).length > 0;

/**
 * The lines below an unfolded folder: each reason with what it keeps out, in the table's own columns, then
 * what is new or changed.
 */
export function partsOf(row: Row, found: Reasons): Row[] {
  const line = (id: string, name: string, files: number, bytes: number, more: Partial<Row> = {}): Row => ({
    ...row, name, used: 0, as: null, unknown: null, total: bytes, backed: 0, excluded: bytes, share: null, files, backedFiles: 0, excludedFiles: files, lastBacked: null, repos: "", backblaze: 0, modified: null, listed: null,
    states: undefined, reasons: null, rule: null, state: null, limit: null, branch: null as Branch, part: { id, places: [] }, ...more,
  });
  const [isNew, changed] = (["new", "changed"] as const).map((state) => row.states?.[state] ?? [0, 0]) as [[number, number], [number, number]];
  return [
    ...found.reasons.map((r, i) => {
      const places = r.repos.flatMap(({ repo, sources }): Place[] => sources.flatMap(({ why }) => {
        if (!why) return [];
        const isPolicy = why.kind !== "ignore_file";
        const target = why.owner === "(global)" ? "global" : why.owner;
        return [{ repo, name: !isPolicy ? why.anchor : target === "global" ? say({ key: "exclude:global" }) : folderOf(target), policy: isPolicy ? target : null, file: isPolicy ? null : why.name }];
      }));
      const once = places.filter((p, j) => places.findIndex((q) => q.repo === p.repo && q.name === p.name && q.file === p.file) === j);
      return line(`${i} ${r.kind} ${r.rule ?? ""}`, inFull(r), r.files, r.bytes, { rule: r.rule, repos: [...new Set(once.map((p) => p.repo))].join("+"), part: { id: `${i} ${r.kind} ${r.rule ?? ""}`, places: once } });
    }),
    ...(found.rest.count ? [line("rest", say({ key: "excluded:reasonFull.rest", values: { count: found.rest.count } }), found.rest.files, found.rest.bytes)] : []),
    ...(isNew[0] ? [line("new", say({ key: "excluded:details.state.new" }), ...isNew)] : []),
    ...(changed[0] ? [line("changed", say({ key: "excluded:details.state.changed" }), ...changed, { excluded: 0, excludedFiles: 0, backed: changed[1], backedFiles: changed[0] })] : []),
  ];
}
