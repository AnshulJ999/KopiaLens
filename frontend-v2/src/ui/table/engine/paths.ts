/**
 * A path that doesn't fit gives up letters at its start and keeps its last folder, which is what tells
 * two rows apart. CSS alone leaves a gap where a letter only half fits, so the start gets the exact
 * width of the letters that do. The whole path stays in the page, for copying and for its tooltip.
 */
const FEWEST = 3; // letters worth showing before the "…"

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
  const room = first.clientWidth - Number.parseFloat(paddingLeft) - Number.parseFloat(paddingRight);
  if (room <= 0) return;
  for (const cell of cells) {
    const path = cell.firstElementChild;
    const [start, end] = path?.children ?? [];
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
