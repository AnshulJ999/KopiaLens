import { say } from "@/text/text";

import { cellText, isNumber } from "../cells";
import type { Column, Pill, SavedLayout } from "../columns";

const SAMPLE = 500;
const HEADER_EXTRA = 0.9; // rem: the padding, and a little air
const CELL_EXTRA = 0.8;
const SORT_ARROW = 1.6;
const CLOSE = 2; // letters: a text this much shorter than the longest can still be wider
const BUTTON_EXTRA = 1.25;
const BOLDER = 1.06; // a status is semibold, the measuring font is not
const PILL_TEXT = 0.84; // a pill's letters beside the table's (table.css)
const PILL_AROUND = 1; // rem: its padding, border and margin
const SIGN = 1.0625; // rem: a sign and the gap before it
const TITLE = "700";

let canvas: CanvasRenderingContext2D | null = null;

/** Measures text in the font a table is written in. */
export function measurer(host: HTMLElement, weight?: string): (text: string) => number {
  canvas ??= document.createElement("canvas").getContext("2d");
  const { fontWeight, fontSize, fontFamily } = getComputedStyle(host);
  const font = `${weight ?? fontWeight} ${fontSize} ${fontFamily}`;
  return (text) => {
    if (!canvas) return text.length * 7;
    if (canvas.font !== font) canvas.font = font;
    return canvas.measureText(text).width;
  };
}

const rem = () => Number.parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;

/** Figures are drawn with digits of one width, that of a 0. */
const evenly = (text: string): string => text.replace(/\d/g, "0");

/** The room a mark takes beside a time or a size. */
const markWidth = ({ sign, label }: Pill, measure: (text: string) => number, unit: number): number =>
  (sign ? SIGN * unit : measure(" ") + measure(evenly(label)) * PILL_TEXT + PILL_AROUND * unit);

/**
 * The width each column needs for what it holds, in pixels: worked out from a sample of the rows, so
 * a table never has to be laid out twice to find out. `looked`: how many rows to look at.
 */
export function naturalWidths<Row>(host: HTMLElement, columns: readonly Column<Row>[], rows: readonly Row[], sorted: string, looked = SAMPLE): Record<string, number> {
  const measure = measurer(host);
  const measureTitle = measurer(host, TITLE);
  const unit = rem();
  const step = Math.max(1, Math.floor(rows.length / looked));
  const sample = rows.filter((_, i) => i % step === 0).slice(0, looked);
  const widths: Record<string, number> = {};
  for (const column of columns) {
    const { cell } = column;
    const title = measureTitle(say({ key: column.title })) + (HEADER_EXTRA + (column.id === sorted ? SORT_ARROW : 0)) * unit;
    let content: number;
    if (cell.kind === "actions") {
      content = 0;
      for (const row of sample) {
        const labels = cell.actions.filter((a) => a.applies?.([row]) !== false).map((a) => say(a.label([row])));
        const status = cell.status?.(row);
        const buttons = labels.reduce((sum, label) => sum + measure(label) + BUTTON_EXTRA * unit, 0);
        content = Math.max(content, buttons + (status ? measure(status.label) * BOLDER + (status.progress === undefined ? 0.5 : 1.75) * unit : 0));
      }
    } else {
      // Only the longest texts can be the widest.
      const texts = new Set(sample.map((row) => (isNumber(column) ? evenly(cellText(cell, row)) : cellText(cell, row))));
      let longest = 0;
      for (const text of texts) longest = Math.max(longest, text.length);
      content = 0;
      for (const text of texts) if (text.length >= longest - CLOSE) content = Math.max(content, measure(text));
      if (cell.kind === "pills") content += (cell.open ? 1.75 : 1) * unit;
      if (cell.kind === "time" && cell.mark) {
        for (const row of sample) { const mark = cell.mark(row); if (mark) content = Math.max(content, measure(evenly(cellText(cell, row))) + markWidth(mark, measure, unit)); }
      }
      if (cell.kind === "bar") content += 5 * unit;
      if (cell.kind === "name" || (cell.kind === "path" && cell.mark)) content += 1.75 * unit;
      if (cell.kind === "size" && cell.before) {
        for (const row of sample) { const marks = cell.before(row); if (marks.length) content = Math.max(content, marks.reduce((sum, m) => sum + markWidth(m, measure, unit), measure(evenly(cellText(cell, row))))); }
      }
    }
    const wanted = Math.max(title, content + CELL_EXTRA * unit);
    widths[column.id] = Math.ceil(Math.min((column.max ?? 40) * unit, Math.max((column.min ?? 3.5) * unit, wanted)));
  }
  return widths;
}

/** The growing column's width: what the others leave, between its own needs and its maximum. */
export function grownWidth<Row>(columns: readonly Column<Row>[], widths: Record<string, number>, layout: SavedLayout, room: number): number | null {
  const grows = columns.find((c) => c.grows);
  if (!grows || layout.fit || layout.widths?.[grows.id] !== undefined) return null;
  const others = columns.reduce((sum, c) => (c === grows ? sum : sum + (widths[c.id] ?? 0)), 0);
  const unit = rem();
  const least = Math.min(widths[grows.id] ?? 0, (grows.min ?? 12) * unit);
  return Math.floor(Math.min((grows.max ?? 60) * unit, Math.max(least, room - others)));
}
