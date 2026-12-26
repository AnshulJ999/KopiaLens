import type { Item } from "@/actions/holders";
import type { Branch, Column, PlainRow, Sort, Value } from "@/ui/table/columns";
import { inOrder } from "@/ui/table/cells";
import type { TreeChild } from "./data";

/** A file or folder in Tree, or a line that only says something (`plain`). */
export interface TreeRow {
  id: string;
  plain: PlainRow | null;
  item: Item;
  /** What the opened folders are remembered under. */
  tree: string;
  name: string;
  size: number | null;
  physical: number | null;
  /** Of its folder, in percent. */
  share: number | null;
  files: number | null;
  versions: Value<number>;
  modified: string | null;
  lastSeen: string | null;
  physicalAll: Value<number>;
  reclaimable: Value<number>;
  /** The same when the identical copies elsewhere go too. */
  withCopies?: Value<number>;
  sources: Value<number>;
  level: number;
  /** Undefined in the list, which has no carets. */
  branch: Branch | undefined;
}

/** What is known about the folders under an opened one. */
export interface Level {
  children: readonly TreeChild[] | undefined;
  failed: boolean;
  retry: () => void;
}

export interface Extras {
  physicalAll: Value<number>;
  reclaimable: Value<number>;
  withCopies?: Value<number>;
  sources?: Value<number>;
}

interface Build {
  repo: string;
  tree: string;
  /** Null where the rows of several backups are merged. */
  source: string | null;
  snapshot: string | null;
  columns: readonly Column<TreeRow>[];
  sort: Sort;
  /** Folders open in place; null in the list, where they are opened one at a time. */
  opened: ReadonlySet<string> | null;
  levels: ReadonlyMap<string, Level>;
  /** How many rows of a long folder show. */
  shown: Readonly<Record<string, number>>;
  showMore: (folder: string, count: number) => void;
  extrasOf: (path: string, folder: boolean) => Extras;
  versionsOf: (path: string) => Value<number>;
  words: { more: (next: number, left: number) => string; failed: string; empty: string };
}

/** How many rows of one folder show at first in the tree, and how many more each time. */
export const AT_ONCE = 300;

const blank = (b: Build, id: string, level: number, plain: PlainRow): TreeRow => ({
  id, plain, item: { repo: b.repo, path: "", folder: false, source: b.source }, tree: b.tree, name: "", size: null, physical: null, share: null, files: null, versions: null,
  modified: null, lastSeen: null, physicalAll: null, reclaimable: null, sources: null, level, branch: null,
});

function rowOf(b: Build, child: TreeChild, total: number, level: number): TreeRow {
  const folder = child.type === "folder";
  const { physicalAll, reclaimable, withCopies = null, sources = null } = b.extrasOf(child.path, folder);
  const level0 = b.levels.get(child.path);
  const isOpen = !!b.opened?.has(child.path);
  return {
    id: child.path,
    plain: null,
    item: { repo: b.repo, path: child.path, folder, source: child.source ?? b.source, snapshot: b.snapshot, size: child.size, physical: child.physical },
    tree: b.tree,
    name: child.name,
    size: child.size,
    physical: child.physical,
    share: (100 * (child.size ?? 0)) / total,
    files: child.files,
    versions: folder ? b.versionsOf(child.path) : child.versions ?? null,
    modified: child.modified || null,
    lastSeen: child.last_seen ?? null,
    physicalAll,
    reclaimable, withCopies,
    sources: b.source ? 1 : sources,
    level,
    branch: !b.opened ? undefined : !folder ? null : !isOpen ? "closed" : level0?.children || level0?.failed ? "open" : "loading",
  };
}

/** One folder's rows in order, each opened folder followed by its own. */
export function rowsOf(b: Build, folder: string, children: readonly TreeChild[], level = 0): TreeRow[] {
  const total = children.reduce((sum, c) => sum + (c.size ?? 0), 0) || 1;
  const all = inOrder(children.map((c) => rowOf(b, c, total, level)), b.columns, b.sort);
  if (!b.opened) return all;
  const count = b.shown[folder] ?? AT_ONCE;
  const rows = all.slice(0, count).flatMap((row) => {
    const under = row.branch === "open" ? b.levels.get(row.id) : undefined;
    if (!under) return [row];
    if (!under.children) return [row, blank(b, `${row.id}|failed`, level + 1, { text: b.words.failed, run: under.retry })];
    if (!under.children.length) return [row, blank(b, `${row.id}|empty`, level + 1, { text: b.words.empty })];
    return [row, ...rowsOf(b, row.id, under.children, level + 1)];
  });
  const left = all.length - count;
  if (left > 0) rows.push(blank(b, `${folder}|more`, level, { text: b.words.more(Math.min(AT_ONCE, left), left), run: () => b.showMore(folder, count + AT_ONCE) }));
  return rows;
}

/** The first row inside a folder leads back up, and stays in view. */
export const upRow = (b: Build, text: string, run: () => void): TreeRow => blank(b, "|up", 0, { text, icon: "up", fixed: true, run });
