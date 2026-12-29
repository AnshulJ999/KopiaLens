/**
 * A path that doesn't fit gives up letters at its start and keeps its last folder, which is what tells
 * two rows apart. CSS alone leaves a gap where a letter only half fits, so the start gets the exact
 * width of the letters that do. The whole path stays in the page, for copying and for its tooltip.
 */
const FEWEST = 3; // letters worth showing before the "…"
const BESIDE = 6; // pixels between a path and what stands beside it
const LEVEL = 1.125; // rem that each level moves a name in (table.css)
const SPARE = 1; // pixels: the browser rounds, and half a pixel too little costs the last folder three letters

/** How many letters of `text` fit in this room. */
function fitting(text: string, room: number, measure: (text: string) => number): number {
  let [low, high] = [0, text.length];
  while (low < high) {
    const middle = Math.ceil((low + high) / 2);
    if (measure(text.slice(0, middle)) <= room) low = middle;
    else high = middle - 1;
  }
  return low;
}

/**
 * Cuts the paths of one column's cells, those that weren't cut for its width yet. The table knows how wide
 * the column is; asking a cell would make the browser lay out the whole table right after it was built.
 */
export function cutPaths(cells: readonly HTMLElement[], width: number, measure: (text: string) => number): void {
  const [first] = cells;
  if (!first) return;
  const { paddingLeft, paddingRight, borderLeftWidth, borderRightWidth } = getComputedStyle(first);
  const inside = [paddingLeft, paddingRight, borderLeftWidth, borderRightWidth].reduce((left, side) => left - Number.parseFloat(side), Math.floor(width));
  if (inside <= 0) return;
  // The browser draws the "…" by itself, so it is measured by itself: a font sets some pairs closer.
  const dots = measure("…");
  const rem = Number.parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
  // What stands beside a path in its cell, its icon or a mark, takes room of its own.
  const found = cells.flatMap((cell) => {
    const path = cell.querySelector<HTMLElement>(".kl-path");
    if (!path) return [];
    const beside = path.parentElement === cell ? 0 : [...path.parentElement?.children ?? []].reduce((sum, e) => (e === path ? sum : sum + e.getBoundingClientRect().width + BESIDE), 0);
    const level = Number(path.parentElement?.style.getPropertyValue("--level")) || 0;
    return [{ path, room: inside - beside - level * LEVEL * rem }];
  });
  for (const { path, room } of found) {
    const [start, end] = path.children;
    if (!(path instanceof HTMLElement) || !(start instanceof HTMLElement) || !start.classList.contains("kl-gives")) continue;
    if (path.dataset.cut === String(room)) continue;
    path.dataset.cut = String(room);
    const text = start.textContent ?? "";
    const left = room - measure(end?.textContent ?? "");
    // Where even the last folder is too long, it is cut as well, by CSS.
    const letters = measure(text) <= left ? text.length : Math.max(fitting(text, left - dots - SPARE, measure), Math.min(FEWEST, text.length));
    const exact = letters < text.length;
    if (!exact && !start.style.width) continue;
    start.style.flex = exact ? "none" : "";
    start.style.minWidth = exact ? "0" : "";
    start.style.width = exact ? `${(measure(text.slice(0, letters)) + dots + 0.5).toFixed(1)}px` : "";
  }
}
