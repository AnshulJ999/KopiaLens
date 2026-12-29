import type { TypedFilter } from "@/api/shapes";
import { SEARCH, type SearchView, type TypedFor } from "./data";

const GB = 1e9;
const inGb = (bytes: number | string | null) => (bytes === null ? "" : String(Number((Number(bytes) / GB).toPrecision(3))));
const written = (value: number | string | null) => (value === null ? "" : String(value));

/** What a typed filter would be in the boxes, or null where there is no box for it. */
function boxesOf({ name, not, text, least, most }: TypedFilter): Partial<SearchView> | null {
  if (name === "ext") return not ? { hide: text } : { ext: text };
  if (not) return null;
  switch (name) {
    case "size": return { minGb: inGb(least), maxGb: inGb(most) };
    case "versions": return most === null ? { versions: written(least) } : null;
    case "copies": return { shared: written(least) };
    case "is": return { deleted: true };
    case "seen": return { from: written(least), to: written(most) };
    default: return null;
  }
}

/** The text without some of its filters. */
function without(text: string, gone: readonly TypedFilter[]): string {
  return gone.toSorted((a, b) => b.from - a.from).reduce((rest, f) => `${rest.slice(0, f.from).trimEnd()} ${rest.slice(f.to).trimStart()}`, text).trim();
}

export interface InStep {
  /** The view with the typed filters in their boxes. */
  shown: SearchView;
  /** Changes a box. A filter that was typed leaves the text and goes on in its box. */
  change: (part: Partial<SearchView>) => void;
  /** Typed filters that no box has, each with the way to take it out. */
  others: { filter: TypedFilter; clear: () => void }[];
  /** The text without any filter. */
  words: string;
  /** What looks like a filter and couldn't be read. */
  unread: readonly string[];
}

/** Keeps the boxes and what is typed in step: the server says which filters stand in the text, and where. */
export function inStep(view: SearchView, change: (part: Partial<SearchView>) => void, typed: TypedFor | undefined): InStep {
  // An answer to another text says nothing about places in this one.
  const { filters, unread } = typed?.q === view.q ? typed : { filters: [], unread: [] };
  const boxed: { filter: TypedFilter; boxes: Partial<SearchView> }[] = [];
  const others: TypedFilter[] = [];
  const isFree = (box: keyof SearchView) => view[box] === SEARCH[box] && !boxed.some((b) => box in b.boxes);
  for (const filter of filters) {
    const boxes = boxesOf(filter);
    if (boxes && (Object.keys(boxes) as (keyof SearchView)[]).every(isFree)) boxed.push({ filter, boxes });
    else others.push(filter);
  }
  return {
    shown: Object.assign({ ...view }, ...boxed.map((b) => b.boxes)) as SearchView,
    change: (part) => {
      const moved = "q" in part ? [] : boxed.filter((b) => Object.keys(b.boxes).some((box) => box in part));
      change(moved.length ? { ...Object.assign({}, ...moved.map((b) => b.boxes)) as Partial<SearchView>, ...part, q: without(view.q, moved.map((b) => b.filter)) } : part);
    },
    others: others.map((filter) => ({ filter, clear: () => change({ q: without(view.q, [filter]) }) })),
    words: without(view.q, filters),
    unread,
  };
}
