import { useEffect, useEffectEvent, useMemo, useRef, useState } from "react";

import type { Action, Permissions } from "@/actions/action";
import { useIsPhone } from "@/look/layout";
import { say } from "@/text/text";
import { ActionMenu } from "@/ui/menu/ActionMenu";
import { testId } from "@/ui/testids";
import { Cards } from "./Cards";
import type { SavedLayout, TableSpec } from "./columns";
import type { TableEngine } from "./engine/engine";
import { createTabulator } from "./engine/tabulator";
import { ColumnMenu } from "./ColumnMenu";
import { resetLayout, useAppAlign, useLayout } from "./layouts";

interface Props<Row> {
  /** Keep it the same between renders: a new one builds the table again. */
  spec: TableSpec<Row>;
  rows: readonly Row[];
  may: Permissions;
  onSelect?: (rows: Row[]) => void;
}

/** The one table of the app. On a phone the same columns become cards. */
export function Table<Row>(props: Props<Row>) {
  return useIsPhone() ? <Cards {...props} /> : <Grid {...props} />;
}

const byId = <Row,>(actions: readonly (Action<Row> | null)[], id: string) => actions.find((a) => a?.id === id);

function Grid<Row>({ spec, rows, may, onSelect }: Props<Row>) {
  const host = useRef<HTMLDivElement>(null);
  const engine = useRef<TableEngine<Row> | null>(null);
  const [saved, changeLayout] = useLayout(spec.id);
  const appAlign = useAppAlign();
  const layout = useMemo((): SavedLayout => ({ ...saved, aligned: saved.aligned ?? appAlign }), [saved, appAlign]);
  const [menu, setMenu] = useState<{ rows: Row[]; at: { x: number; y: number } } | null>(null);
  const [columnMenu, setColumnMenu] = useState<{ column: string; at: { x: number; y: number } } | null>(null);

  // The rows' own buttons show what may run, and are drawn again when that changes.
  const allowed = useRef(may);
  useEffect(() => {
    allowed.current = may;
    engine.current?.refresh();
  }, [may]);

  // What the table itself changed must not come back to it as a new layout.
  const known = useRef<SavedLayout>(layout);
  const build = useEffectEvent((element: HTMLDivElement, described: TableSpec<Row>) => createTabulator<Row>(element, {
    spec: described,
    rows,
    layout,
    may: () => allowed.current,
    events: {
      onOpen: (row) => spec.open?.(row),
      onSelect: (chosen) => onSelect?.(chosen),
      onMenu: (chosen, at) => setMenu({ rows: chosen, at }),
      onHeaderMenu: (column, at) => setColumnMenu({ column, at }),
      onAction: (id, row) => {
        const inRow = spec.columns.flatMap((c) => (c.cell.kind === "actions" ? c.cell.actions : []));
        void (byId(inRow, id) ?? byId(spec.actions, id))?.run([row]);
      },
      onSort: () => { /* server-sorted tables ask for their rows again */ },
      onLayout: (change) => {
        known.current = { ...known.current, ...change };
        changeLayout(change);
      },
    },
  }));

  useEffect(() => {
    if (!host.current) return;
    const made = build(host.current, spec);
    engine.current = made;
    return () => {
      engine.current = null;
      made.destroy();
    };
  }, [spec]);

  useEffect(() => engine.current?.setRows(rows), [rows]);

  // Another window changed this table's layout.
  useEffect(() => {
    if (JSON.stringify(layout) === JSON.stringify(known.current)) return;
    known.current = layout;
    engine.current?.applyLayout(layout);
  }, [layout]);

  return (
    <div className="relative min-h-0 flex-1">
      <div ref={host} role="grid" data-testid={testId.table(spec.id)} tabIndex={0} className="kl-table h-full" />
      {rows.length === 0 && <p className="pointer-events-none absolute inset-x-0 top-16 text-center text-sm text-muted">{say({ key: spec.empty })}</p>}
      <ColumnMenu
        at={columnMenu?.at ?? null}
        column={spec.columns.find((c) => c.id === columnMenu?.column)}
        columns={spec.columns}
        layout={layout}
        onChange={changeLayout}
        onReset={() => resetLayout(spec.id)}
        onClose={() => setColumnMenu(null)}
      />
      <ActionMenu at={menu?.at ?? null} things={menu?.rows ?? []} actions={spec.actions} may={may} onClose={() => setMenu(null)} />
    </div>
  );
}
