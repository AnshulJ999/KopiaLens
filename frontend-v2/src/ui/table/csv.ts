import { say } from "@/text/text";
import { inOrder } from "./cells";
import type { Column, SavedLayout, TableSpec } from "./columns";

/** The value itself rather than how it is shown: bytes and ISO times, which a spreadsheet can work with. */
function plain<Row>({ cell, raw }: Column<Row>, row: Row): string {
  if (cell.kind === "actions") return "";
  const value = raw ? raw(row) : cell.value(row);
  if (value === null || value === undefined || typeof value === "symbol") return "";
  return typeof value === "object" ? value.map((p) => p.label).join(", ") : String(value);
}

const quoted = (text: string): string => (/[",\r\n]/.test(text) ? `"${text.replace(/"/g, '""')}"` : text);

/** The table as it stands: its visible columns in their order, sorted the same way. */
export function toCsv<Row>({ columns, sort: own, order: given, plain: isPlain }: TableSpec<Row>, rows: readonly Row[], { order, hidden, shown, sort = own }: SavedLayout): string {
  const at = (c: Column<Row>) => { const i = order?.indexOf(c.id) ?? -1; return i < 0 ? columns.indexOf(c) : i; };
  const visible = columns.filter((c) => c.cell.kind !== "actions" && (c.optional ? shown?.includes(c.id) : !hidden?.includes(c.id))).toSorted((a, b) => at(a) - at(b));
  const things = rows.filter((row) => !isPlain?.(row));
  const sorted = given ? things : inOrder(things, columns, sort);
  return [visible.map((c) => say({ key: c.title })), ...sorted.map((row) => visible.map((c) => plain(c, row)))]
    .map((line) => line.map(quoted).join(",")).join("\n");
}
