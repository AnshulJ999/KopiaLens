import * as format from "@/format/format";
import { i18next } from "@/text/i18n";
import { type Cell, type Column, FAILED, NOT_YET, NOTHING, PENDING, type SavedLayout, type Sort } from "./columns";

/** Why a cell has no value to show, as text; undefined when it has one. */
function missing(value: unknown): string | undefined {
  if (value === PENDING) return i18next.t("format:pending");
  if (value === NOTHING) return "";
  if (value === NOT_YET) return i18next.t("format:notYet");
  if (value === FAILED) return i18next.t("format:failed");
  if (value === null || value === undefined || value === "") return i18next.t("format:none");
  return undefined;
}

/** A cell as plain text: for its width, an export, a phone's card and screen readers. */
export function cellText<Row>(cell: Cell<Row>, row: Row): string {
  if (cell.kind === "actions") return "";
  const value = cell.value(row);
  const none = missing(value);
  if (none !== undefined) return none;
  switch (cell.kind) {
    case "size": return format.size(value as number);
    case "count": {
      const text = format.count(value as number);
      return cell.signed && (value as number) > 0 ? `+${text}` : cell.signed && value === 0 ? cell.signed : text;
    }
    case "ratio": return `${format.fixed(value as number, cell.digits ?? 1)}x`;
    case "percent": return `${format.fixed(value as number, cell.digits ?? 1)}%`;
    case "bar": return `${format.fixed(value as number, 1)}%`;
    case "time": return cell.day ? format.day(value as string | number) : format.time(value as string | number, cell.fresh, cell.as).shown;
    case "duration": return format.duration(value as number);
    case "pills": return [(value as readonly { label: string }[]).map((p) => p.label).join(", "), cell.more?.(row)].filter(Boolean).join(" ");
    default: return value as string;
  }
}

const NUMBERS = new Set<Cell<unknown>["kind"]>(["size", "count", "ratio", "percent", "duration"]);
export const isNumber = <Row>({ cell }: Column<Row>): boolean => NUMBERS.has(cell.kind);
export const alignOf = <Row>(column: Column<Row>): "start" | "center" | "end" =>
  column.align ?? (isNumber(column) ? "end" : "start");

/** The columns as the user arranged them: their alignment and their own way of writing times. */
export const withChoices = <Row>(columns: readonly Column<Row>[], { align, aligned, times }: SavedLayout): Column<Row>[] =>
  columns.map((column) => {
    const side = align?.[column.id] ?? (aligned === "auto" ? undefined : aligned);
    const as = times?.[column.id];
    if (!side && !as) return column;
    return {
      ...column,
      ...(side && { align: side }),
      ...(as && column.cell.kind === "time" && { cell: { ...column.cell, as } }),
    };
  });

/** The columns with something to say that the user has on screen, in their order. */
export function shownIn<Row>(columns: readonly Column<Row>[], { order, hidden, shown }: SavedLayout): Column<Row>[] {
  const at = (c: Column<Row>) => { const i = order?.indexOf(c.id) ?? -1; return i < 0 ? columns.indexOf(c) : i; };
  return columns.filter((c) => c.cell.kind !== "actions" && (c.optional ? shown?.includes(c.id) : !hidden?.includes(c.id))).toSorted((a, b) => at(a) - at(b));
}

/** What a column is ordered by. Rows without a value come first going up, last going down. */
export function sortKey<Row>(column: Column<Row>, row: Row): string | number {
  if (column.sort && column.sort.by === "value" && column.sort.key) return column.sort.key(row);
  const { cell } = column;
  if (cell.kind === "actions") return 0;
  const value = cell.value(row);
  if (value === null || value === undefined || typeof value === "symbol") return ["text", "path", "name", "link"].includes(cell.kind) ? "" : -Infinity;
  if (cell.kind === "time") return format.toDate(value as string | number).getTime();
  if (cell.kind === "pills") return (value as readonly unknown[]).length;
  return value as string | number;
}

const words = new Intl.Collator(undefined, { sensitivity: "base", numeric: true });
export const compare = (a: string | number, b: string | number): number =>
  typeof a === "number" && typeof b === "number" ? (a === b ? 0 : a < b ? -1 : 1) : words.compare(String(a), String(b));

/** 1 or -1 where only one of two keys has a value and the column keeps the others at the end; 0 where the keys decide. */
export const missingLast = <Row>({ sort }: Column<Row>, a: string | number, b: string | number): number =>
  sort && sort.by === "value" && sort.missing && (a === -Infinity) !== (b === -Infinity) ? (a === -Infinity ? 1 : -1) : 0;

/** Rows in the order a sort asks for; as they are when the column isn't there or can't be sorted. */
export function inOrder<Row>(rows: readonly Row[], columns: readonly Column<Row>[], { column: id, descending }: Sort): Row[] {
  const column = columns.find((c) => c.id === id);
  if (!column || column.sort === false) return [...rows];
  const keys = new Map(rows.map((row) => [row, sortKey(column, row)]));
  return rows.toSorted((a, b) => {
    const [x, y] = [keys.get(a) ?? "", keys.get(b) ?? ""];
    return missingLast(column, x, y) || compare(x, y) * (descending ? -1 : 1);
  });
}
