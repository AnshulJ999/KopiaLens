import { folderKey, folderOf, ownerOf } from "@/data/owners";
import type { Overview } from "@/data/policies";
import { separatorOf, withoutEnd } from "@/format/paths";

/** Windows doesn't tell upper from lower case, so neither does a comparison of its paths. */
const plain = (path: string): string => { const whole = withoutEnd(path); return separatorOf(path) === "/" ? whole : whole.toLowerCase(); };

/** Whether `path` is `folder` or somewhere inside it. */
function isWithin(path: string, folder: string): boolean {
  const [inner, outer] = [plain(path), plain(folder)];
  return inner === outer || inner.startsWith(outer.endsWith(separatorOf(folder)) ? outer : outer + separatorOf(folder));
}

export interface ListedPolicy {
  target: string;
  /** How many of the policies above it, on the same computer, are for a folder it is in. */
  depth: number;
  rules: number | null;
}

/** The sources in order, network shares last, each set in under the ones whose folder it is in. */
export function listed({ sources }: Overview): ListedPolicy[] {
  const depth = new Map<string, number>();
  return sources.toSorted((a, b) => folderKey(a.source).localeCompare(folderKey(b.source))).map(({ source, rule_count: rules }) => {
    const folder = folderOf(source);
    const above = [...depth].filter(([other]) => ownerOf(other) === ownerOf(source) && plain(folderOf(other)) !== plain(folder) && isWithin(folder, folderOf(other)));
    const own = above.reduce((most, [, d]) => Math.max(most, d + 1), 0);
    depth.set(source, own);
    return { target: source, depth: own, rules };
  });
}

/** The policy that rules a path: that of the deepest folder it is in, else Global's. */
export function nearest({ sources, others }: Overview, created: readonly string[], owner: string, path: string): string {
  const all = [...sources.map((s) => s.source), ...others.filter((o) => o.kind === "folder").map((o) => o.target), ...created];
  const above = all.filter((target) => (!owner || ownerOf(target) === owner) && isWithin(path, folderOf(target)));
  return above.toSorted((a, b) => folderOf(b).length - folderOf(a).length)[0] ?? "global";
}

/** A typed folder the way kopia names one, or null when it isn't a full path. */
export function fullFolder(typed: string): string | null {
  const path = typed.trim();
  if (/^[A-Za-z]:[\\/]?$/.test(path)) return `${path.slice(0, 2)}\\`;
  if (!/^[A-Za-z]:[\\/]/.test(path) && !path.startsWith("/") && !path.startsWith("\\\\")) return null;
  return path.length > 1 ? path.replace(/[\\/]+$/, "") || "/" : path;
}
