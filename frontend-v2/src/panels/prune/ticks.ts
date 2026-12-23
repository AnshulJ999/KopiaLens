import { toDate } from "@/format/format";
import type { PruneRow } from "./data";

export interface Keep { firstLast: boolean; newest: boolean; monthly: boolean; pinned: boolean }
export const KEEP: Keep = { firstLast: false, newest: false, monthly: false, pinned: true };

/**
 * The rows to remove once every rule has kept its own; the rules add up. "Pinned" only protects: by
 * itself it removes nothing. Null when no rule asks for anything. Rows come oldest first.
 */
export function ticksOf(rows: readonly PruneRow[], keep: Keep, newest: number): Set<number> | null {
  if (!keep.firstLast && !keep.newest && !keep.monthly) return null;
  const months = new Set<string>();
  const newestOfMonth = new Set(rows.toReversed().filter((r) => {
    const day = toDate(r.last);
    const month = `${day.getFullYear()}-${day.getMonth()}`;
    if (months.has(month)) return false;
    months.add(month);
    return true;
  }).map((r) => r.id));
  const isKept = (r: PruneRow, i: number) => (keep.firstLast && (i === 0 || i === rows.length - 1)) || (keep.newest && i >= rows.length - Math.max(1, newest))
    || (keep.monthly && newestOfMonth.has(r.id)) || (keep.pinned && r.pinned);
  return new Set(rows.filter((r, i) => !isKept(r, i)).map((r) => r.id));
}

export const biggest = (rows: readonly PruneRow[], count: number): PruneRow[] => rows.filter((r) => r.frees > 0).toSorted((a, b) => b.frees - a.frees).slice(0, Math.max(1, count));
