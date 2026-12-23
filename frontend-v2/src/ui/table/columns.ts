import type { Action } from "@/actions/action";
import type { TextKey } from "@/text/text";

/**
 * How a screen describes a table. A cell says what it is and the table draws it, so no screen writes
 * markup or knows which engine is underneath, and the same columns become cards on a phone.
 */

/** A value that isn't there yet: still being worked out, or never worked out for this row. */
export const PENDING = Symbol("pending");
export const NOT_YET = Symbol("not yet");
type Value<T> = T | null | undefined | typeof PENDING | typeof NOT_YET;

type Read<Row, T> = (row: Row) => Value<T>;

/** Colours with a meaning, from the theme. */
export type Tone = "neutral" | "ok" | "warn" | "danger" | "accent";

/** A short word with a colour: "overdue", "pinned". */
export interface Pill {
  label: string;
  tone: Tone;
  tip?: string;
}

/** One column's own way of writing times, over the app-wide choice. */
export type TimeAs = "relative" | "absolute" | "both";

export type Cell<Row> =
  | { kind: "text"; value: Read<Row, string> }
  /** A path keeps its end when it is cut, and is never translated. */
  | { kind: "path"; value: Read<Row, string> }
  /** A file or folder with its icon. */
  | { kind: "name"; value: Read<Row, string>; folder: (row: Row) => boolean; note?: Read<Row, string> }
  | { kind: "size"; value: Read<Row, number>; tone?: (row: Row) => Tone }
  | { kind: "count"; value: Read<Row, number> }
  | { kind: "ratio"; value: Read<Row, number>; digits?: number }
  | { kind: "percent"; value: Read<Row, number> }
  /** A share of the whole, drawn as a bar behind the number. */
  | { kind: "bar"; value: Read<Row, number> }
  /** `fresh`: the time says how recent something is, so the automatic format counts back from now. */
  | { kind: "time"; value: Read<Row, string | number>; fresh?: boolean; as?: TimeAs; mark?: (row: Row) => Pill | null; tip?: (row: Row) => string | null }
  | { kind: "duration"; value: Read<Row, number> }
  | { kind: "pills"; value: Read<Row, readonly Pill[]> }
  /** Text that does something when clicked, such as opening the source. */
  | { kind: "link"; value: Read<Row, string>; open: (row: Row) => void }
  /** Buttons in the row itself, from the same list the menus use, after what is going on with it. */
  | { kind: "actions"; actions: readonly Action<Row>[]; status?: (row: Row) => Pill | null };

export interface Column<Row> {
  /** Its name in saved layouts and in test ids. Renaming it loses the user's width. */
  id: string;
  title: TextKey;
  tip?: TextKey;
  cell: Cell<Row>;
  /** What an export says, where the cell shows something shorter. */
  raw?: Read<Row, string | number>;
  /** Numbers sit at the end and everything else at the start, unless said otherwise. */
  align?: "start" | "center" | "end";
  /** Columns fit their content between these widths, in rem. */
  min?: number;
  max?: number;
  /** Takes the spare room, up to its maximum. One per table, usually the name. */
  grows?: boolean;
  /** "server": the order comes with the rows, under this name. False: it can't be sorted. */
  sort?: { by: "value"; key?: (row: Row) => string | number } | { by: "server"; name: string } | false;
  /** Off until the user turns it on in the column menu. */
  optional?: boolean;
  /** Its place on a phone's card; columns without one are left out there. */
  card?: "title" | "value" | "note";
}

export interface Sort {
  column: string;
  descending: boolean;
}

export interface TableSpec<Row> {
  /** The name its layout is saved under. */
  id: string;
  columns: readonly Column<Row>[];
  rowId: (row: Row) => string;
  sort: Sort;
  /** One row is highlighted, or many are picked with Ctrl and Shift for a shared action. */
  select: "one" | "many";
  /** The row's menu, in order; null is a dividing line. */
  actions: readonly (Action<Row> | null)[];
  /** Double-click, Enter, or a tap on a phone's card. */
  open?: (row: Row) => void;
  /** Rows per page; every row in one scrolling list when left out. */
  pageSize?: number;
  empty: TextKey;
}

/** What the user changed about a table. Saved only on a change, so a default can still improve later. */
export interface SavedLayout {
  version: 1;
  order?: string[];
  hidden?: string[];
  shown?: string[];
  widths?: Record<string, number>;
  align?: Record<string, "start" | "center" | "end">;
  /** The whole table's alignment, over the app-wide setting; a column's own choice still wins. */
  aligned?: "auto" | "start" | "center" | "end" | undefined;
  /** Every column as wide as what it holds, instead of one taking the spare room. */
  fit?: true | undefined;
  times?: Record<string, TimeAs>;
  /** Columns that stay in view when the table scrolls sideways. */
  pinned?: string[];
  sort?: Sort;
}
