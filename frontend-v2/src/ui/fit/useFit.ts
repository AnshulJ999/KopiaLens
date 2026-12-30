import { useState } from "react";
import { flushSync } from "react-dom";

export interface Fit {
  /** The row's width in pixels; 0 until it has been measured, which is before the first paint. */
  room: number;
  /** Natural width of every part, by its `data-fit` name, and of every `data-fixed` one as it stands. */
  widths: Readonly<Record<string, number>>;
}

function watch(row: HTMLElement, onChange: (fit: Fit) => void): () => void {
  let last = "";
  const measure = () => {
    const widths: Record<string, number> = {};
    for (const part of row.querySelectorAll<HTMLElement>("[data-parts] [data-fit]")) {
      widths[part.dataset.fit ?? ""] = Math.ceil(part.getBoundingClientRect().width);
    }
    for (const part of row.querySelectorAll<HTMLElement>("[data-fixed]")) widths[part.dataset.fixed ?? ""] = Math.ceil(part.getBoundingClientRect().width);
    const fit = { room: Math.floor(row.clientWidth), widths };
    const now = JSON.stringify(fit);
    if (now === last || !fit.room) return;
    last = now;
    // Before the browser paints, so a row never shows at the wrong width first.
    flushSync(() => onChange(fit));
  };
  const observer = new ResizeObserver(measure);
  observer.observe(row);
  // A part can be such a row itself, with parts of its own
  for (const parts of row.querySelectorAll("[data-parts]")) observer.observe(parts);
  for (const part of row.querySelectorAll("[data-fixed]")) observer.observe(part);
  return () => observer.disconnect();
}

/**
 * Tells a row how much room it has and how wide each of its parts would be, so it can decide what to
 * show instead of wrapping. The row holds a hidden copy of every part in every form, in an element
 * marked `data-parts` (FitParts), each named with `data-fit`. Parts that are always shown whole are
 * measured where they are and carry `data-fixed`.
 */
export function useFit(): [fit: Fit, row: (element: HTMLElement | null) => (() => void) | undefined] {
  const [fit, setFit] = useState<Fit>({ room: 0, widths: {} });
  return [fit, (element) => (element ? watch(element, setFit) : undefined)];
}
