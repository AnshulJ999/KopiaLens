import { DotsThree } from "@phosphor-icons/react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { Permissions } from "@/actions/action";
import { say } from "@/text/text";
import { ActionMenu } from "@/ui/menu/ActionMenu";
import { testId } from "@/ui/testids";
import { cellText, compare, sortKey, withChoices } from "./cells";
import type { Column, Pill, TableSpec, Tone } from "./columns";
import { useLayout } from "./layouts";

const TONE: Record<Tone, string> = { neutral: "", ok: "text-ok", warn: "text-warn", danger: "text-danger", accent: "text-accent" };

/** What is going on with a row: its status, and marks such as "overdue". */
const newsOf = <Row,>(columns: readonly Column<Row>[], row: Row): Pill[] =>
  columns.flatMap(({ cell }) => (cell.kind === "actions" ? cell.status?.(row) : cell.kind === "time" ? cell.mark?.(row) : null) ?? []);

/** A table on a phone: one card per row, with the columns that name a place on it. */
export function Cards<Row>({ spec, rows, may }: { spec: TableSpec<Row>; rows: readonly Row[]; may: Permissions }) {
  const { t } = useTranslation(["common"]);
  const [layout] = useLayout(spec.id);
  const [menu, setMenu] = useState<{ row: Row; at: { x: number; y: number } } | null>(null);
  const columns = withChoices(spec.columns, layout);
  const place = (where: "title" | "value" | "note") => columns.filter((c) => c.card === where);
  const sort = layout.sort ?? spec.sort;
  const by = spec.columns.find((c) => c.id === sort.column);
  const inOrder = by && !(by.sort && by.sort.by === "server")
    ? rows.toSorted((a, b) => compare(sortKey(by, a), sortKey(by, b)) * (sort.descending ? -1 : 1))
    : rows;
  return (
    <div className="min-h-0 flex-1 overflow-auto" data-testid={testId.table(spec.id)}>
      {rows.length === 0 && <p className="mt-10 text-center text-sm text-muted">{say({ key: spec.empty })}</p>}
      <ul className="flex flex-col gap-2 pb-2">
        {inOrder.map((row) => (
          <li key={spec.rowId(row)} data-row={spec.rowId(row)} className="flex items-stretch rounded-lg border border-bd bg-surface [contain-intrinsic-size:auto_4rem] [content-visibility:auto]">
            <button type="button" onClick={() => spec.open?.(row)} className="grid min-w-0 flex-1 grid-cols-[1fr_auto] gap-x-3 gap-y-0.5 py-2.5 pl-3 text-left">
              <span className="truncate text-sm font-medium" translate="no">{place("title").map((c) => cellText(c.cell, row)).join(" ")}</span>
              <span className="text-sm tabular-nums">{place("value").map((c) => cellText(c.cell, row)).join(" ")}</span>
              <span className="col-span-2 truncate text-xs text-muted">
                {place("note").map((c) => cellText(c.cell, row)).join(" · ")}
                {newsOf(columns, row).map((n) => <span key={n.label} className={TONE[n.tone]}> · {n.label}</span>)}
              </span>
            </button>
            {spec.actions.length > 0 && (
              <button type="button" aria-label={t("common:moreActions")} className="grid w-11 shrink-0 place-items-center text-muted"
                onClick={(e) => { const box = e.currentTarget.getBoundingClientRect(); setMenu({ row, at: { x: box.right, y: box.bottom } }); }}>
                <DotsThree size={20} weight="bold" />
              </button>
            )}
          </li>
        ))}
      </ul>
      <ActionMenu at={menu?.at ?? null} things={menu ? [menu.row] : []} actions={spec.actions} may={may} onClose={() => setMenu(null)} />
    </div>
  );
}
