import type { Permissions } from "@/actions/action";
import type { SavedLayout, Sort, TableSpec } from "../columns";

/**
 * What the app asks of a table library. One file implements it (tabulator.ts); another library can be
 * tried by writing a second one, without a change to any screen.
 */
export interface TableEngine<Row> {
  /**
   * Shows these rows. Rows that kept their id stay where they are and only the changed ones are drawn
   * again, so scroll, selection and a click in flight survive. The same array does nothing.
   */
  setRows: (rows: readonly Row[]) => void;
  /** Draws some rows again, when what they show depends on more than the row. */
  refresh: (ids?: readonly string[]) => void;
  applyLayout: (layout: SavedLayout) => void;
  select: (ids: readonly string[]) => void;
  focus: () => void;
  destroy: () => void;
}

export interface EngineEvents<Row> {
  onOpen: (row: Row) => void;
  onSelect: (rows: Row[]) => void;
  /** Right-click, the menu key, or a row's "…". The rows are the selection the menu acts on. */
  onMenu: (rows: Row[], at: { x: number; y: number }) => void;
  onHeaderMenu: (column: string, at: { x: number; y: number }) => void;
  /** A button inside a row. */
  onAction: (action: string, row: Row) => void;
  onSort: (sort: Sort) => void;
  /** The user changed the layout; a table never reports what it set up by itself. */
  onLayout: (change: Partial<SavedLayout>) => void;
}

export interface EngineSetup<Row> {
  spec: TableSpec<Row>;
  rows: readonly Row[];
  layout: SavedLayout;
  /** What may run now, asked each time a row's buttons are drawn. */
  may: () => Permissions;
  events: EngineEvents<Row>;
}

export type CreateEngine = <Row>(host: HTMLElement, setup: EngineSetup<Row>) => TableEngine<Row>;
