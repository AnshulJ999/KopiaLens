import { type ReactNode, useEffect, useEffectEvent, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { Action, Permissions } from "@/actions/action";
import { hold } from "@/data/held";
import { useIsPhone } from "@/look/layout";
import { say } from "@/text/text";
import { cn } from "@/ui/cn";
import { Loading } from "@/ui/Loading";
import { ActionMenu } from "@/ui/menu/ActionMenu";
import { testId } from "@/ui/testids";
import { Cards } from "./Cards";
import type { SavedLayout, Sort, TableSpec } from "./columns";
import type { TableEngine } from "./engine/engine";
import { createTabulator } from "./engine/tabulator";
import { ColumnMenu } from "./ColumnMenu";
import { copyEntries, copyRows } from "./copyRows";
import { resetLayout, useAppAlign, useLayout } from "./layouts";

export interface TableProps<Row> {
  /** Keep it the same between renders: a new one builds the table again. */
  spec: TableSpec<Row>;
  rows: readonly Row[];
  may: Permissions;
  /** What the rows are of, such as the open folder: another one starts at the top, or where it was left. */
  about?: string;
  /** The rows picked with Ctrl and Shift; none once the table is built anew. */
  onSelect?: (rows: Row[]) => void;
  /** Picks exactly these rows when it changes to another object. */
  pick?: { ids: readonly string[] } | undefined;
  /** Clears the selection when it goes up. */
  cleared?: number;
  /** The rows on screen, for values worked out as they come into view. */
  onVisible?: (rows: Row[]) => void;
  /** For rows that come in order: how they are, and what a click on a title asks for. Left out, the table keeps it in its layout. */
  sort?: Sort;
  onSort?: (sort: Sort) => void;
  /** Said when there are no rows, over the description's own words. */
  empty?: ReactNode;
  /** An answer is on its way, and these rows are of the question before. */
  waiting?: boolean;
}

/** The one table of the app. On a phone the same columns become cards. */
export function Table<Row>(props: TableProps<Row>) {
  return useIsPhone() ? <Cards {...props} /> : <Grid {...props} />;
}

const byId = <Row,>(actions: readonly (Action<Row> | null)[], id: string) => actions.find((a) => a?.id === id);

function Grid<Row>({ spec, rows, may, about = "", onSelect, pick, cleared = 0, onVisible, sort, onSort, empty, waiting }: TableProps<Row>) {
  const { t } = useTranslation("table");
  const host = useRef<HTMLDivElement>(null);
  const engine = useRef<TableEngine<Row> | null>(null);
  const [saved, changeLayout] = useLayout(spec.id);
  const appAlign = useAppAlign();
  const layout = useMemo((): SavedLayout => ({ ...saved, aligned: saved.aligned ?? appAlign }), [saved, appAlign]);
  const [menu, setMenu] = useState<{ rows: Row[]; at: { x: number; y: number } } | null>(null);
  const [columnMenu, setColumnMenu] = useState<{ column: string; at: { x: number; y: number } } | null>(null);
  const [several, setSeveral] = useState(false);

  // While someone is picking rows, new data waits (data/held.ts). One highlighted row is not picking.
  useEffect(() => (several ? hold() : undefined), [several]);

  // The rows' own buttons show what may run, and are drawn again when that changes.
  const allowed = useRef(may);
  useEffect(() => {
    allowed.current = may;
    engine.current?.refresh();
  }, [may]);

  // What the table itself changed must not come back to it as a new layout.
  const known = useRef<SavedLayout>(layout);
  const keepLayout = (change: Partial<SavedLayout>) => {
    known.current = { ...known.current, ...change };
    changeLayout(change);
  };
  const build = useEffectEvent((element: HTMLDivElement, described: TableSpec<Row>) => createTabulator<Row>(element, {
    spec: described,
    rows,
    about,
    sort,
    layout,
    may: () => allowed.current,
    events: {
      onOpen: (row) => spec.open?.(row),
      onSelect: (chosen) => { setSeveral(chosen.length > 1); onSelect?.(chosen); },
      onVisible: (seen) => onVisible?.(seen),
      onMenu: (chosen, at) => setMenu({ rows: chosen, at }),
      onHeaderMenu: (column, at) => setColumnMenu({ column, at }),
      onCopy: (chosen) => copyRows(spec, chosen),
      onAction: (id, row, column, from) => {
        const cell = spec.columns.find((c) => c.id === column)?.cell;
        if (id === "branch" && cell?.kind === "name") return cell.toggle?.(row);
        if (id === "link" && cell?.kind === "link") return cell.open(row);
        if (id === "opens" && cell?.kind === "pills") return cell.open?.(row)?.(from);
        if (id === "flag" && cell?.kind === "time") return cell.flag?.(row)?.open?.(from);
        const inRow = cell?.kind === "actions" ? cell.actions : [];
        void (byId(inRow, id) ?? byId(spec.actions, id))?.run([row]);
      },
      onSort: (next) => { if (onSort) onSort(next); else keepLayout({ sort: next }); },
      onLayout: keepLayout,
    },
  }));

  const forget = useEffectEvent(() => {
    setSeveral(false);
    onSelect?.([]);
  });
  useEffect(() => {
    if (!host.current) return;
    const made = build(host.current, spec);
    engine.current = made;
    return () => {
      engine.current = null;
      made.destroy();
      forget();
    };
  }, [spec]);

  useEffect(() => engine.current?.setRows(rows, about), [rows, about]);

  const sortedBy = sort && `${sort.column} ${sort.descending ? "desc" : "asc"}`;
  const showSort = useEffectEvent(() => { if (sort) engine.current?.showSort(sort); });
  useEffect(() => { if (sortedBy) showSort(); }, [sortedBy]);

  useEffect(() => { if (cleared) engine.current?.select([]); }, [cleared]);

  // What was asked for before this table was there is over.
  const pickedBefore = useRef(pick);
  useEffect(() => {
    if (!pick || pick === pickedBefore.current) return;
    pickedBefore.current = pick;
    engine.current?.select(pick.ids);
  }, [pick]);

  // Another window changed this table's layout.
  useEffect(() => {
    if (JSON.stringify(layout) === JSON.stringify(known.current)) return;
    known.current = layout;
    engine.current?.applyLayout(layout);
  }, [layout]);

  return (
    <div className={cn("relative min-h-0 flex-1", waiting && (rows.length ? "kl-waiting" : "kl-first"))}>
      {/* The engine adds class names of its own to this element, so it never gets others here. */}
      <div ref={host} role="grid" aria-busy={waiting} data-testid={testId.table(spec.id)} tabIndex={0} className="kl-table h-full" />
      {rows.every((row) => spec.plain?.(row)) && !waiting && (
        <div className="pointer-events-none absolute inset-x-0 top-20 text-center text-sm text-muted *:pointer-events-auto">{empty ?? say({ key: spec.empty })}</div>
      )}
      {!rows.length && waiting && <Loading className="pointer-events-none absolute inset-x-0 top-20" />}
      <ColumnMenu
        at={columnMenu?.at ?? null}
        column={spec.columns.find((c) => c.id === columnMenu?.column)}
        columns={spec.columns}
        layout={layout}
        onChange={changeLayout}
        onReset={() => resetLayout(spec.id)}
        onClose={() => setColumnMenu(null)}
      />
      <ActionMenu at={menu?.at ?? null} things={menu?.rows ?? []} actions={spec.actions} may={may} copies={menu ? copyEntries(spec, menu.rows) : []}
        after={(menu?.rows.length ?? 0) > 1 ? [{ id: "clear-selection", label: t("clearSelection"), run: () => engine.current?.select([]) }] : []}
        onClose={() => { setMenu(null); engine.current?.menuClosed(); }} />
    </div>
  );
}
