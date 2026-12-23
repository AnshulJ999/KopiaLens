import type { Fit } from "@/ui/fit/useFit";

const GAP = 6;

/**
 * Which items of a toolbar move into its "…" so the rest stays on one row. `leaves` says who goes
 * first; items without it never go.
 */
export function planToolbar({ room, widths }: Fit, items: readonly { id: string; leaves?: number | undefined }[], hasMenu: boolean): Set<string> {
  const folded = new Set<string>();
  if (!room) return folded;
  const needed = () => {
    const shown = items.filter(({ id }) => !folded.has(id)).map(({ id }) => widths[`item:${id}`] ?? 0);
    if (hasMenu || folded.size) shown.push(widths.more ?? 0);
    return shown.reduce((sum, w) => sum + w, 0) + GAP * Math.max(0, shown.length - 1);
  };
  const leaving = items.flatMap((item) => (item.leaves === undefined ? [] : [{ id: item.id, leaves: item.leaves }])).toSorted((a, b) => a.leaves - b.leaves);
  for (const { id } of leaving) {
    if (needed() <= room) break;
    folded.add(id);
  }
  return folded;
}
