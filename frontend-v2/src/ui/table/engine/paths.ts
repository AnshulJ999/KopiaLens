/**
 * A path that doesn't fit gives up letters at its start and keeps its last folder, which is what tells
 * two rows apart. CSS alone leaves a gap where a letter only half fits, so the start gets the exact
 * width of the letters that do. The whole path stays in the page, for copying and for its tooltip.
 */
const FEWEST = 3; // letters worth showing before the "…"
const BESIDE = 6; // pixels between a path and what stands beside it

/** How many letters of `text` fit with a "…" behind them. */
function fitting(text: string, room: number, measure: (text: string) => number): number {
  let [low, high] = [0, text.length];
  while (low < high) {
    const middle = Math.ceil((low + high) / 2);
    if (measure(`${text.slice(0, middle)}…`) <= room) low = middle;
    else high = middle - 1;
  }
  return low;
}

/**
 * Cuts the paths of one column's cells, those that weren't cut for its width yet. The width is read once,
 * before anything is changed: reading it again after each cell would lay the page out once per row.
 */
export function cutPaths(cells: readonly HTMLElement[], measure: (text: string) => number): void {
  const [first] = cells;
  if (!first) return;
  const { paddingLeft, paddingRight } = getComputedStyle(first);
  const inside = first.clientWidth - Number.parseFloat(paddingLeft) - Number.parseFloat(paddingRight);
  if (inside <= 0) return;
  // What stands beside a path in its cell, its icon or a mark, takes room of its own.
  const found = cells.flatMap((cell) => {
    const path = cell.querySelector<HTMLElement>(".kl-path");
    if (!path) return [];
    const beside = path.parentElement === cell ? 0 : [...path.parentElement?.children ?? []].reduce((sum, e) => (e === path || !(e instanceof HTMLElement) ? sum : sum + e.offsetWidth + BESIDE), 0);
    return [{ path, room: inside - beside }];
  });
  for (const { path, room } of found) {
    const [start, end] = path.children;
    if (!(path instanceof HTMLElement) || !(start instanceof HTMLElement) || !start.classList.contains("kl-gives")) continue;
    if (path.dataset.cut === String(room)) continue;
    path.dataset.cut = String(room);
    const text = start.textContent ?? "";
    const left = room - measure(end?.textContent ?? "");
    const letters = measure(text) <= left ? text.length : fitting(text, left, measure);
    const exact = letters < text.length && letters >= FEWEST;
    if (!exact && !start.style.width) continue;
    start.style.flex = exact ? "none" : "";
    start.style.width = exact ? `${(measure(`${text.slice(0, letters)}…`) + 0.5).toFixed(1)}px` : "";
  }
}
