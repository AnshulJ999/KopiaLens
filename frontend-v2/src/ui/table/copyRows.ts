import { nameOf } from "@/format/paths";
import { i18next } from "@/text/i18n";
import { copyText } from "@/ui/copy";
import type { MenuEntry } from "@/ui/menu/entries";
import { notify } from "@/ui/notice";
import { cellText, shownIn, withChoices } from "./cells";
import type { CopiedParts, TableSpec } from "./columns";
import { layoutNow } from "./layouts";

type Part = keyof CopiedParts<unknown>;
const PARTS = ["name", "path", "source", "id"] as const satisfies readonly Part[];

/** One part of each row, every value once. */
function partsOf<Row>({ copy = {} }: TableSpec<Row>, rows: readonly Row[], part: Part): string[] {
  const { path } = copy;
  const read = copy[part] ?? (part === "name" && path ? (row: Row) => { const whole = path(row); return whole && nameOf(whole); } : undefined);
  return [...new Set(rows.flatMap((row) => read?.(row) || []))];
}

/** The rows as they are on screen, a tab between two columns: a spreadsheet puts each in a cell of its own. */
function linesOf<Row>(spec: TableSpec<Row>, rows: readonly Row[]): string {
  const layout = layoutNow(spec.id);
  const columns = shownIn(withChoices(spec.columns, layout), layout);
  const text = ({ cell }: (typeof columns)[number], row: Row): string => {
    const value = cell.kind === "actions" ? null : cell.value(row);
    return value === null || value === undefined || typeof value === "symbol" ? "" : cellText(cell, row).replace(/\s+/g, " ");
  };
  return rows.map((row) => columns.map((c) => text(c, row)).join("\t")).join("\n");
}

/** What can be copied of these rows: a part of them, or all that is on screen. */
export function copyEntries<Row>(spec: TableSpec<Row>, rows: readonly Row[]): MenuEntry[] {
  const parts = PARTS.map((part) => ({ part, values: partsOf(spec, rows, part) }));
  const paths = parts.find((p) => p.part === "path")?.values ?? [];
  return [
    // A drive's name is its path, so it isn't offered twice.
    ...parts.filter(({ part, values }) => values.length > 0 && !(part === "name" && values.join("\n") === paths.join("\n")))
      .map(({ part, values }): MenuEntry => ({ id: `copy-${part}`, label: i18next.t(`table:copy.${part}`, { count: values.length }), testId: `action-copy-${part}`, run: () => copyText(values.join("\n")) })),
    { id: "copy-row", label: i18next.t("table:copy.row", { count: rows.length }), testId: "action-copy-row", run: () => copyText(linesOf(spec, rows)) },
  ];
}

/** What Ctrl+C takes: the paths of the rows, or the rows themselves in a table without any. It says which. */
export function copyRows<Row>(spec: TableSpec<Row>, rows: readonly Row[]): string {
  const paths = partsOf(spec, rows, "path");
  notify(i18next.t(paths.length ? "table:copy.donePath" : "table:copy.doneRow", { count: paths.length || rows.length }));
  return paths.length ? paths.join("\n") : linesOf(spec, rows);
}
