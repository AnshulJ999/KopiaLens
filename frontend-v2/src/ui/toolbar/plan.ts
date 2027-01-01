import type { Fit } from "@/ui/fit/useFit";

const GAP = 6;

interface Planned {
  id: string;
  leaves?: number | undefined;
  short?: unknown;
}

/**
 * What a toolbar does to stay on one row: items with a shorter form take it first, then items move into
 * its "…". `leaves` says who goes first, and those with the same number go together; items without it never go.
 */
export function planToolbar({ room, widths }: Fit, items: readonly Planned[], hasMenu: boolean): { folded: Set<string>; shortened: Set<string> } {
  const folded = new Set<string>();
  const shortened = new Set<string>();
  if (!room) return { folded, shortened };
  const needed = () => {
    const shown = items.filter(({ id }) => !folded.has(id)).map(({ id }) => widths[shortened.has(id) ? `short:${id}` : `item:${id}`] ?? 0);
    if (hasMenu || folded.size) shown.push(widths.more ?? 0);
    return shown.reduce((sum, w) => sum + w, 0) + GAP * Math.max(0, shown.length - 1);
  };
  for (const { id, short } of items) {
    if (needed() <= room) break;
    if (short) shortened.add(id);
  }
  const leaving = items.flatMap((item) => (item.leaves === undefined ? [] : [{ id: item.id, leaves: item.leaves }])).toSorted((a, b) => a.leaves - b.leaves);
  for (const { leaves } of leaving) {
    if (needed() <= room) break;
    for (const other of leaving) if (other.leaves === leaves) folded.add(other.id);
  }
  return { folded, shortened };
}
