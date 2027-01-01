import type { Action } from "@/actions/action";
import type { TextKey } from "@/text/text";

/**
 * How a screen describes a table. A cell says what it is and the table draws it, so no screen writes
 * markup or knows which engine is underneath, and the same columns become cards on a phone.
 */

/** A value that isn't there yet: still being worked out, or never worked out for this row. */
export const PENDING = Symbol("pending");
export const NOT_YET = Symbol("not yet");
/** It doesn't have one and never will: a folder's copies. The cell stays empty. */
export const NOTHING = Symbol("nothing");
/** Asked for, and it didn't work. */
export const FAILED = Symbol("failed");
export type Value<T> = T | null | undefined | typeof PENDING | typeof NOT_YET | typeof FAILED | typeof NOTHING;

/** A value worked out once its row comes into view: until it is asked for, it is on its way. */
export const later = <T>(value: Value<T>): Value<T> => (value === undefined ? PENDING : value);

type Read<Row, T> = (row: Row) => Value<T>;

/** Colours with a meaning, from the theme. */
export type Tone = "neutral" | "ok" | "warn" | "danger" | "accent";

/** A short word with a colour: "overdue", "pinned". */
export interface Pill {
  label: string;
  tone: Tone;
  tip?: string;
  /** Something is running: a small circle that fills to this many percent, or turns while nobody can say. */
  progress?: number | null;
  /** A colour of its own instead of the tone, for things people tell apart by colour (`kl-rt-…` in table.css). */
  badge?: string;
  /** A small sign after a time instead of the word, which its tooltip then says. */
  sign?: "clock" | "warning";
  /** Drawn as a piece of code, such as a rule, or as plain text. */
  as?: "code" | "text";
}

/** A time that needs a look: drawn in the colour of a warning over a dotted line. A click says more beside it. */
export interface Flag {
  tip: string;
  open?: (from: DOMRect) => void;
}

/** A row that isn't a thing: "Up to Photos", "Show 300 more". Only its text shows, and it can't be picked. */
export interface PlainRow {
  text: string;
  icon?: "up";
  /** Stays in view above the rows. */
  fixed?: boolean;
  /** What a click on it does. */
  run?: () => void;
}

/** Whether a row's children show: it has none (null, which keeps the caret's room), they are hidden, shown, or on their way. */
export type Branch = "closed" | "open" | "loading" | null;

interface Look<Row> {
  /** The figure the whole table is about. */
  strong?: boolean;
  tone?: (row: Row) => Tone | undefined;
  tip?: (row: Row) => string | null | undefined;
}

/** One column's own way of writing times, over the app-wide choice. */
export type TimeAs = "relative" | "absolute" | "both";

export type Cell<Row> =
  | { kind: "text"; value: Read<Row, string> } & Look<Row>
  /** A path keeps its end when it is cut, and is never translated. */
  | {
    kind: "path"; value: Read<Row, string>; /** A check in front, or a sign that it is left out. */ mark?: (row: Row) => boolean;
    /** The rows are files, so on a phone the name comes first and its folder below. */
    files?: boolean;
  }
  /** A file or folder with its icon. In a tree, `level` moves it in and `branch` opens what is under it. */
  | {
    kind: "name"; value: Read<Row, string>; folder: (row: Row) => boolean; note?: (row: Row) => string | null; pill?: (row: Row) => Pill | null;
    /** It is neither a file nor a folder, so it gets no icon. */
    bare?: (row: Row) => boolean;
    level?: (row: Row) => number; branch?: (row: Row) => Branch | undefined; toggle?: (row: Row) => void;
  }
  /** `before`: short marks in front of it, such as the repositories that hold it. */
  | { kind: "size"; value: Read<Row, number>; before?: (row: Row) => readonly Pill[] } & Look<Row>
  /** `signed`: a difference, written with its sign; the value is how "no difference" is written. */
  | { kind: "count"; value: Read<Row, number>; signed?: "0" | "+0" } & Look<Row>
  | { kind: "ratio"; value: Read<Row, number>; digits?: number } & Look<Row>
  | { kind: "percent"; value: Read<Row, number>; digits?: number } & Look<Row>
  /** A share of the whole, drawn as a bar behind the number. */
  | { kind: "bar"; value: Read<Row, number> }
  /** `fresh`: the time says how recent something is, so the automatic format counts back from now. */
  | { kind: "time"; value: Read<Row, string | number>; fresh?: boolean; as?: TimeAs; /** The date alone. */ day?: boolean; mark?: (row: Row) => Pill | null; tip?: (row: Row) => string | null; /** Something is wrong with it. */ flag?: (row: Row) => Flag | null }
  | { kind: "duration"; value: Read<Row, number> }
  /** `open`: a click says more, beside the cell it was on; null for a row without more. `more`: how much isn't shown. */
  | { kind: "pills"; value: Read<Row, readonly Pill[]>; open?: (row: Row) => ((from: DOMRect) => void) | null; more?: (row: Row) => string | null }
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
  /**
   * "server": the order comes with the rows, under this name. False: it can't be sorted. `missing`:
   * rows without a value stay at the end both ways, for a column that fills in while it is looked at.
   */
  sort?: { by: "value"; key?: (row: Row) => string | number; missing?: "last" } | { by: "server"; name: string } | false;
  /** Off until the user turns it on in the column menu. */
  optional?: boolean;
  /** Its place on a phone's card; columns without one are left out there. */
  card?: "title" | "value" | "note";
  /** How a card writes it, where the value alone doesn't say what it is: a card has no column titles. */
  cardText?: (row: Row) => string | undefined;
}

export interface Sort {
  column: string;
  descending: boolean;
}

/** What a row stands for, for copying it. A part that is left out, or empty for a row, isn't offered. */
export interface CopiedParts<Row> {
  /** Left out where there is a path: its last part is the name then. */
  name?: (row: Row) => string | null | undefined;
  path?: (row: Row) => string | null | undefined;
  source?: (row: Row) => string | null | undefined;
  id?: (row: Row) => string | null | undefined;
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
  /** What "Copy" offers besides the row itself. Every table has that entry, also one without actions. */
  copy?: CopiedParts<Row>;
  /** Double-click, Enter, or a tap on a phone's card. */
  open?: (row: Row) => void;
  /** The rows come in their order already, and a click on a title only asks for another one. */
  order?: "given";
  /** Rows that aren't things (see PlainRow); null for all others. */
  plain?: (row: Row) => PlainRow | null;
  /** Rows that matter less here, such as the ones that stay when the table is about what goes. */
  faded?: (row: Row) => boolean;
  /** Rows per page; every row in one scrolling list when left out. */
  pageSize?: number;
  empty: TextKey;
}

/** What the user changed about a table. Saved only on a change, so a default can still improve later. */
export interface SavedLayout {
  version: 1;
  /** The user put the table back to how it comes, so what they chose in the classic page is over too. */
  fresh?: true;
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
  /** What those columns are called, for the list behind the header's time button. */
  timeNames?: Record<string, string>;
  /** Columns that stay in view when the table scrolls sideways. */
  pinned?: string[];
  sort?: Sort;
}
