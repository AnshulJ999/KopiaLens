import type { Fit } from "@/ui/fit/useFit";

export interface HeaderPlan {
  indexLine: boolean;
  chips: string[];
  /** Behind the "+N" chip. */
  rest: string[];
}

const MOST = 3;
const EDGES = 32;
const GAP = 12;
const BETWEEN = 8;
const SEARCH = 144;

/**
 * What the header has room for beside its fixed parts and a usable search box. The index line says
 * more than it does, so it goes first; then chips move behind "+N", the last one first.
 */
export function planHeader({ room, widths }: Fit, chips: readonly string[], hasLine: boolean): HeaderPlan {
  const w = (name: string) => widths[name] ?? 0;
  const free = room - EDGES - w("logo") - w("picker") - SEARCH - w("buttons") - 3 * GAP;
  const plan = (shown: number, indexLine: boolean): HeaderPlan => ({ indexLine, chips: chips.slice(0, shown), rest: chips.slice(shown) });
  const fits = ({ indexLine, chips: shown, rest }: HeaderPlan) => {
    const parts = [...shown.map((c) => `chip:${c}`), ...(rest.length ? ["chip:rest"] : []), ...(indexLine ? ["index-line"] : [])];
    return parts.reduce((sum, name) => sum + w(name) + BETWEEN, 0) <= free;
  };
  const most = Math.min(MOST, chips.length);
  if (!room) return plan(most, hasLine);
  if (hasLine && fits(plan(most, true))) return plan(most, true);
  for (let shown = most; shown > 0; shown--) {
    if (fits(plan(shown, false))) return plan(shown, false);
  }
  return plan(0, false);
}
