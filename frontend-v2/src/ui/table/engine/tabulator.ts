import {
  type ColumnComponent, type ColumnDefinition, FormatModule, FrozenColumnsModule, InteractionModule, MoveColumnsModule,
  PageModule, ResizeColumnsModule, type RowComponent, SelectRowModule, SortModule, Tabulator,
} from "tabulator-tables";

import { alignOf, compare, isNumber, sortKey, withChoices } from "../cells";
import { say } from "@/text/text";
import type { Column, Sort } from "../columns";
import { draw } from "./draw";
import type { CreateEngine } from "./engine";
import { cutPaths } from "./paths";
import { grownWidth, measurer, naturalWidths } from "./widths";

// Only the parts the app uses; the full library is twice the size.
Tabulator.registerModule([
  FormatModule, FrozenColumnsModule, InteractionModule, MoveColumnsModule, PageModule, ResizeColumnsModule, SelectRowModule, SortModule,
]);

/** Tabulator keeps plain records it can index; the app's row rides along untouched. */
interface Item<Row> {
  id: string;
  row: Row;
}

const SIDE = { start: "left", center: "center", end: "right" } as const;

/** One line of text plus the density's padding, in pixels. The line under a row comes on top. */
function rowHeight(): number {
  const page = getComputedStyle(document.documentElement);
  const rem = Number.parseFloat(page.fontSize) || 16;
  const size = (name: string, usual: number) => Number.parseFloat(page.getPropertyValue(name)) || usual;
  return Math.round(rem * (size("--row-line", 1.3125) + 2 * size("--cell-py", 0.25)));
}

/** Pages, for people who want them, with their words from our own texts. */
const pages = (size: number) => {
  const word = (key: "first" | "last" | "prev" | "next") => say({ key: `table:pages.${key}` });
  const tip = (key: "first" | "last" | "prev" | "next") => say({ key: `table:pages.${key}Tip` });
  return {
    pagination: true,
    paginationSize: size,
    paginationCounter: (_size: number, from: number, _page: number, all: number) =>
      say({ key: "table:pages.counter", values: { from: all ? from : 0, to: Math.min(all, from + size - 1), all } }),
    langs: { default: { pagination: {
      first: word("first"), first_title: tip("first"), last: word("last"), last_title: tip("last"),
      prev: word("prev"), prev_title: tip("prev"), next: word("next"), next_title: tip("next"),
    } } },
  };
};

/** Rows are often made anew from several answers; only what they hold says whether one has to be drawn again. */
const isSame = (a: unknown, b: unknown): boolean => {
  if (a === b) return true;
  if (typeof a !== "object" || typeof b !== "object" || !a || !b) return false;
  const [one, two] = [a as Record<string, unknown>, b as Record<string, unknown>];
  const keys = Object.keys(one);
  return keys.length === Object.keys(two).length && keys.every((k) => one[k] === two[k]);
};

export const createTabulator: CreateEngine = (host, { spec, rows: firstRows, layout: firstLayout, may, events }) => {
  type Row = Parameters<typeof spec.rowId>[0];
  let rows = firstRows;
  let layout = firstLayout;
  let built = false;
  let gone = false;
  // Tabulator reports its own changes like the user's; while this is set they are its own.
  let own = true;
  const items = (list: readonly Row[]): Item<Row>[] => list.map((row) => ({ id: spec.rowId(row), row }));
  const itemOf = (row: RowComponent) => row.getData() as Item<Row>;
  const byId = new Map(spec.columns.map((c) => [c.id, c]));

  const isShown = (c: Column<Row>) => (c.optional ? !!layout.shown?.includes(c.id) : !layout.hidden?.includes(c.id));
  const ordered = () => {
    const at = (c: Column<Row>) => {
      const i = layout.order?.indexOf(c.id) ?? -1;
      return i < 0 ? spec.columns.findIndex((x) => x.id === c.id) : i;
    };
    const pinned = (c: Column<Row>) => (layout.pinned?.includes(c.id) ? 0 : 1);
    return withChoices(spec.columns.toSorted((a, b) => pinned(a) - pinned(b) || at(a) - at(b)), layout);
  };
  const { sort: savedSort } = layout;
  const sort: Sort = savedSort && byId.has(savedSort.column) ? savedSort : spec.sort;
  const measured = () => naturalWidths(host, withChoices(spec.columns, layout), rows, sort.column);
  let natural = measured();
  const widthOf = (c: Column<Row>) => layout.widths?.[c.id] ?? natural[c.id] ?? 80;
  const room = () => host.clientWidth - 2 - (host.querySelector(".tabulator-tableholder")?.matches(":not(:empty)") ? scrollbar() : 0);
  const scrollbar = () => {
    const holder = host.querySelector<HTMLElement>(".tabulator-tableholder");
    return holder ? holder.offsetWidth - holder.clientWidth : 0;
  };
  const grown = () => {
    const shown = ordered().filter(isShown);
    return grownWidth(shown, Object.fromEntries(shown.map((c) => [c.id, widthOf(c)])), layout, room());
  };

  const definition = (c: Column<Row>): ColumnDefinition => {
    const side = SIDE[alignOf(c)];
    return {
      title: say({ key: c.title }),
      field: c.id,
      visible: isShown(c),
      frozen: !!layout.pinned?.includes(c.id),
      width: c.grows ? grown() ?? widthOf(c) : widthOf(c),
      hozAlign: side,
      headerHozAlign: side,
      headerTooltip: c.tip ? say({ key: c.tip }) : true,
      headerSort: c.sort !== false && c.cell.kind !== "actions",
      // With the order coming from the server, a header click only reports what was asked for.
      sorter: c.sort && c.sort.by === "server"
        ? () => 0
        : (_a, _b, a, b) => compare(sortKey(c, itemOf(a).row), sortKey(c, itemOf(b).row)),
      formatter: (cell) => {
        const element = cell.getElement();
        element.dataset.column = c.id;
        element.classList.toggle("kl-num", isNumber(c));
        return draw(c.cell, (cell.getData() as Item<Row>).row, may());
      },
    };
  };

  const table = new Tabulator(host, {
    index: "id",
    data: items(rows),
    columns: ordered().map(definition),
    layout: "fitData",
    height: "100%",
    autoResize: false,
    // Rows drawn beyond the edge, in pixels. The default is a whole screen more, which doubles the
    // cost of opening a table.
    renderVerticalBuffer: 200,
    rowHeight: rowHeight(), // one line each; measuring every row instead is slow
    movableColumns: true,
    placeholder: "",
    initialSort: [{ column: sort.column, dir: sort.descending ? "desc" : "asc" }],
    selectableRows: spec.select === "many" ? true : 1,
    ...(spec.select === "many" && { selectableRowsRangeMode: "click" as const }),
    ...(spec.pageSize && pages(spec.pageSize)),
    rowFormatter: (row) => { row.getElement().dataset.row = itemOf(row).id; },
  });

  const quietly = (change: () => void) => {
    own = true;
    change();
    // Tabulator reports some changes on the next tick.
    setTimeout(() => { own = false; }, 0);
  };
  const fitGrowing = () => {
    const width = grown();
    const column = spec.columns.find((c) => c.grows);
    if (width === null || !column || !isShown(column)) return;
    const live = table.getColumn(column.id);
    if (live && Math.abs(live.getWidth() - width) > 1) quietly(() => { live.setWidth(width); });
  };

  // Cells that say what is going on now can need more room than when the table was built. They get it,
  // unless the user set the width, and keep it, so nothing moves back and forth.
  const lively = spec.columns.filter(({ cell }) => (cell.kind === "actions" && cell.status) || (cell.kind === "time" && cell.mark));
  const makeRoom = () => {
    const needed = lively.length ? naturalWidths(host, lively, rows, sort.column, rows.length) : {};
    const tight = Object.entries(needed).filter(([id, width]) => layout.widths?.[id] === undefined && width > (natural[id] ?? 0));
    if (!tight.length) return;
    natural = { ...natural, ...Object.fromEntries(tight) };
    quietly(() => { for (const [id, width] of tight) table.getColumn(id)?.setWidth(width); });
    fitGrowing();
  };

  const measure = measurer(host);
  const paths = spec.columns.filter((c) => c.cell.kind === "path").map((c) => `.tabulator-cell[data-column="${c.id}"]`);
  const cut = () => { for (const cells of paths) cutPaths([...host.querySelectorAll<HTMLElement>(cells)], measure); };
  // Once a drag or a window resize has come to rest; until then the browser's own "…" stands in.
  let resting: ReturnType<typeof setTimeout> | undefined;
  const cutSoon = () => {
    clearTimeout(resting);
    resting = setTimeout(() => { if (!gone) cut(); }, 60);
  };

  let size = { width: 0, height: 0 };
  const resized = new ResizeObserver(() => {
    const next = { width: host.clientWidth, height: host.clientHeight };
    // Zero while the tab is in the background: nothing to lay out, and the old size still stands.
    if (!built || !next.width || !next.height) return;
    if (next.height !== size.height) table.redraw();
    if (next.width !== size.width) fitGrowing();
    size = next;
    cutSoon();
  });

  table.on("tableBuilt", () => {
    if (gone) return;
    built = true;
    size = { width: host.clientWidth, height: host.clientHeight };
    for (const c of table.getColumns()) c.getElement().dataset.column = c.getField();
    if (rows !== firstRows) void table.replaceData(items(rows));
    fitGrowing();
    cut();
    resized.observe(host);
    setTimeout(() => { own = false; }, 0);
  });

  table.on("scrollVertical", cutSoon); // rows drawn on the way
  table.on("dataSorted", cutSoon);
  const picked = () => table.getSelectedRows().map((r) => itemOf(r).row);
  table.on("rowDblClick", (_e, row) => events.onOpen(itemOf(row).row));
  table.on("rowSelectionChanged", () => events.onSelect(picked()));
  table.on("columnResized", (column: ColumnComponent) => {
    if (own) return;
    layout = { ...layout, widths: { ...layout.widths, [column.getField()]: Math.round(column.getWidth()) } };
    events.onLayout({ widths: layout.widths ?? {} });
    fitGrowing();
    cutSoon();
  });
  table.on("columnMoved", (_column, columns: ColumnComponent[]) => {
    if (own) return;
    layout = { ...layout, order: columns.map((c) => c.getField()) };
    events.onLayout({ order: layout.order ?? [] });
  });
  table.on("dataSorted", (sorters) => {
    const [by] = sorters;
    if (own || !by) return;
    const next: Sort = { column: by.field, descending: by.dir === "desc" };
    events.onSort(next);
    events.onLayout({ sort: next });
  });

  const rowAt = (target: EventTarget | null): RowComponent | null => {
    const id = target instanceof Element ? target.closest<HTMLElement>("[data-row]")?.dataset.row : undefined;
    const row = id === undefined ? false : table.getRow(id);
    return row || null;
  };
  /** A menu acts on what is highlighted, so a row outside the selection becomes the selection. */
  const openMenu = (row: RowComponent, at: { x: number; y: number }) => {
    if (!row.isSelected()) {
      table.deselectRow();
      row.select();
    }
    events.onMenu(picked(), at);
  };
  const onContextMenu = (e: MouseEvent) => {
    const header = (e.target as Element).closest<HTMLElement>(".tabulator-col[data-column]");
    if (header?.dataset.column) {
      e.preventDefault();
      return events.onHeaderMenu(header.dataset.column, { x: e.clientX, y: e.clientY });
    }
    const row = rowAt(e.target);
    if (!row) return;
    e.preventDefault();
    openMenu(row, { x: e.clientX, y: e.clientY });
  };
  const onClick = (e: MouseEvent) => {
    const button = (e.target as Element).closest<HTMLElement>("[data-action]");
    const row = button && rowAt(button);
    if (row && button.dataset.action) events.onAction(button.dataset.action, itemOf(row).row);
  };
  const onMouseDown = (e: MouseEvent) => {
    if (e.shiftKey && rowAt(e.target)) e.preventDefault(); // picks rows, not the text between them
  };
  const move = (by: number, extend: boolean) => {
    const all = table.getRows("active");
    const chosen = table.getSelectedRows();
    const from = chosen.length ? all.indexOf(chosen[chosen.length - 1] as RowComponent) : by > 0 ? -1 : all.length;
    const row = all[Math.min(all.length - 1, Math.max(0, from + by))];
    if (!row) return;
    if (!(extend && spec.select === "many")) table.deselectRow();
    row.select();
    void table.scrollToRow(row, by > 0 ? "bottom" : "top", false).catch(() => { /* already in view */ });
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const page = Math.max(1, Math.floor(host.clientHeight / rowHeight()) - 2);
    const steps: Record<string, number> = { ArrowDown: 1, ArrowUp: -1, PageDown: page, PageUp: -page, Home: -Infinity, End: Infinity };
    const [chosen] = table.getSelectedRows();
    if (e.key in steps) move(steps[e.key] as number, e.shiftKey);
    else if (e.key === "Enter" && chosen) events.onOpen(itemOf(chosen).row);
    else if ((e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey)) && chosen) {
      const box = chosen.getElement().getBoundingClientRect();
      openMenu(chosen, { x: box.left + 24, y: box.bottom });
    } else if (e.key === "a" && (e.ctrlKey || e.metaKey) && spec.select === "many") table.selectRow("active");
    else return;
    e.preventDefault();
  };
  /** A path is drawn in two parts, and the browser would copy a line break between them. */
  const onCopy = (e: ClipboardEvent) => {
    const chosen = document.getSelection()?.toString() ?? "";
    const whole = chosen.replace(/\n(?=[\\/])/g, "");
    if (whole === chosen) return;
    e.clipboardData?.setData("text/plain", whole);
    e.preventDefault();
  };
  host.addEventListener("copy", onCopy);
  host.addEventListener("contextmenu", onContextMenu);
  host.addEventListener("click", onClick);
  host.addEventListener("mousedown", onMouseDown);
  host.addEventListener("keydown", onKeyDown);

  return {
    setRows(next) {
      if (next === rows) return;
      const before = rows;
      rows = next;
      if (!built) return; // tableBuilt picks up the newest rows
      const sameRows = before.length === next.length
        && before.every((row, i) => spec.rowId(row) === spec.rowId(next[i] as Row));
      if (sameRows) {
        const live = new Map(table.getRows().map((r) => [itemOf(r).id, r]));
        next.forEach((row, i) => {
          const component = live.get(spec.rowId(row));
          if (!component) return;
          itemOf(component).row = row;
          if (!isSame(row, before[i])) component.reformat();
        });
        makeRoom();
        cut();
        return;
      }
      const chosen = table.getSelectedRows().map((r) => itemOf(r).id);
      quietly(() => {
        void table.replaceData(items(next)).then(() => {
          const still = new Set(next.map(spec.rowId));
          const ids = chosen.filter((id) => still.has(id));
          if (ids.length) table.selectRow(ids);
          cut();
        });
      });
    },
    refresh(ids) {
      if (!built) return;
      const wanted = ids && new Set(ids);
      for (const row of table.getRows()) if (!wanted || wanted.has(itemOf(row).id)) row.reformat();
      cut();
    },
    applyLayout(next) {
      layout = next;
      if (!built) return;
      natural = measured();
      quietly(() => {
        table.setColumns(ordered().map(definition));
        for (const c of table.getColumns()) c.getElement().dataset.column = c.getField();
        const by = layout.sort ?? spec.sort;
        table.setSort(by.column, by.descending ? "desc" : "asc");
      });
      cutSoon();
    },
    select(ids) {
      table.deselectRow();
      table.selectRow([...ids]);
    },
    focus: () => host.focus(),
    destroy() {
      gone = true;
      clearTimeout(resting);
      resized.disconnect();
      host.removeEventListener("copy", onCopy);
      host.removeEventListener("contextmenu", onContextMenu);
      host.removeEventListener("click", onClick);
      host.removeEventListener("mousedown", onMouseDown);
      host.removeEventListener("keydown", onKeyDown);
      table.destroy();
    },
  };
};
