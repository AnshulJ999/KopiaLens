import type { PointerEvent } from "react";
import { create } from "zustand";
import type { Place } from "./places";

/** The tab the pointer rests on, or that is being pressed: most likely the next one to open. */
export const usePointed = create<{ place: Place | null }>()(() => ({ place: null }));

/** A pointer on its way across the tabs doesn't rest this long on one. */
const REST = 80;
/** The click comes after the finger has already left. */
const GONE = 400;

let timer = 0;
function point(place: Place | null, after: number): void {
  clearTimeout(timer);
  timer = window.setTimeout(() => usePointed.setState({ place }), after);
}

export const pointing = (place: Place) => ({
  onPointerEnter: (e: PointerEvent) => { if (e.pointerType === "mouse") point(place, REST); },
  onPointerDown: () => point(place, 0),
  onPointerLeave: () => point(null, GONE),
});
