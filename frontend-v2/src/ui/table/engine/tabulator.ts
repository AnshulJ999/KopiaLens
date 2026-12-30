import {
  type ColumnComponent, type ColumnDefinition, FormatModule, FrozenColumnsModule, FrozenRowsModule, InteractionModule, MoveColumnsModule,
  PageModule, ResizeColumnsModule, type RowComponent, SelectRowModule, SortModule, Tabulator,
} from "tabulator-tables";

import { alignOf, compare, isNumber, missingLast, sortKey, withChoices } from "../cells";
import { say } from "@/text/text";
import type { Column, Sort } from "../columns";
import { draw, drawPlain } from "./draw";
import type { CreateEngine } from "./engine";
import { cutPaths } from "./paths";
import { grownWidth, measurer, naturalWidths } from "./widths";

// Only the parts the app uses; the full library is twice the size.
Tabulator.registerModule([
  FormatModule, FrozenColumnsModule, FrozenRowsModule, InteractionModule, MoveColumnsModule, PageModule, ResizeColumnsModule, SelectRowModule, SortModule,
]);

// On a double-click the library marks the text of the whole cell. Here that opens the row, and text is marked by dragging.
Object.assign(InteractionModule.prototype, { cellContentsSelectionFixer: () => { /* nothing to mark */ } });

/** Rows count as seen once the table has rested this long, so a fast scroll asks for nothing on the way. */
const REST = 120;

/** What has the keyboard to itself while it is there, or while it has the focus. */
const ON_TOP = ":is([role=dialog], [role=alertdialog], [role=menu], [role=listbox]):not([hidden])";
const TYPES = "input:not([type=checkbox], [type=radio]), textarea, select, [contenteditable]";

/** Tabulator keeps plain records it can index; the app's row rides along untouched. */
interface Item<Row> {
  id: string;
  row: Row;
}

const SIDE = { start: "left", center: "center", end: "right" } as const;

/** One line of text plus the density's padding, in pixels. The line under a row comes on top. */
function rowHeight(host: HTMLElement): number {
  const rem = Number.parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
  const here = getComputedStyle(host);
  const size = (name: string, usual: number) => Number.parseFloat(here.getPropertyValue(name)) || usual;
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

/**
 * Rows are often made anew from several answers; only what they hold says whether one has to be drawn
 * again. What a row does when it is clicked (a function) isn't drawn, and is always taken from the newest.
 */
const isSame = (a: unknown, b: unknown): boolean => {
  if (a === b || (typeof a === "function" && typeof b === "function")) return true;
  if (typeof a !== "object" || typeof b !== "object" || !a || !b) return false;
  const [one, two] = [a as Record<string, unknown>, b as Record<string, unknown>];
  const keys = Object.keys(one);
  return keys.length === Object.keys(two).length && keys.every((k) => isSame(one[k], two[k]));
};

export const createTabulator: CreateEngine = (host, { spec, rows: firstRows, about: firstAbout, sort: givenSort, layout: firstLayout, may, events }) => {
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
  const plainOf = (row: RowComponent) => spec.plain?.(itemOf(row).row) ?? null;
  // Where a plain row says what it says.
  const main = spec.columns.find((c) => c.grows) ?? spec.columns[0];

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
  const sort: Sort = givenSort ?? (savedSort && byId.has(savedSort.column) ? savedSort : spec.sort);
  const things = () => (spec.plain ? rows.filter((row) => !spec.plain?.(row)) : rows);
  const measured = () => naturalWidths(host, withChoices(spec.columns, layout), things(), sort.column);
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

  // Rows that just appeared among the ones that were there.
  let arriving: ReadonlySet<string> = new Set();

  const definition = (c: Column<Row>): ColumnDefinition => {
    const side = SIDE[alignOf(c)];
    return {
      title: say({ key: c.title }),
      field: c.id,
      resizable: "header" as const, // a double-click beside a cell's edge opens the row
      visible: isShown(c),
      frozen: !!layout.pinned?.includes(c.id),
      width: c.grows ? grown() ?? widthOf(c) : widthOf(c),
      hozAlign: side,
      headerHozAlign: side,

      headerSort: c.sort !== false && c.cell.kind !== "actions",
      ...(c.sort && c.sort.by === "server" && { headerSortStartingDir: "desc" as const }),
      // With the order given, a header click only reports what was asked for.
      sorter: spec.order
        ? () => 0
        : (_a, _b, a, b, _column, dir) => { // going down, it is given the two the other way round
          const [x, y] = [sortKey(c, itemOf(a).row), sortKey(c, itemOf(b).row)];
          return missingLast(c, x, y) * (dir === "desc" ? -1 : 1) || compare(x, y);
        },
      formatter: (cell) => {
        const element = cell.getElement();
        const { row } = cell.getData() as Item<Row>;
        const plain = spec.plain?.(row);
        element.dataset.column = c.id;
        element.classList.toggle("kl-num", isNumber(c));
        if (plain) return c.id === main?.id ? drawPlain(plain) : "";
        return draw(c.cell, row, may());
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
    rowHeight: rowHeight(host), // one line each; measuring every row instead is slow
    movableColumns: true,
    placeholder: "",
    initialSort: [{ column: sort.column, dir: sort.descending ? "desc" : "asc" }],
    selectableRows: spec.select === "many" ? true : 1,
    ...(spec.plain && {
      selectableRowsCheck: (row: RowComponent) => !plainOf(row),
      frozenRows: (row: RowComponent) => !!plainOf(row)?.fixed,
    }),
    ...(spec.select === "many" && { selectableRowsRangeMode: "click" as const }),
    ...(spec.pageSize && pages(spec.pageSize)),
    rowFormatter: (row) => {
      const element = row.getElement();
      const item = itemOf(row);
      element.dataset.row = item.id;
      element.classList.toggle("kl-arrives", arriving.has(item.id));
      if (spec.faded) element.classList.toggle("kl-faded", spec.faded(item.row));
    },
  });

  /** Each title carries its column's name, and its explanation as a tooltip. */
  const markTitles = () => {
    for (const live of table.getColumns()) {
      const column = byId.get(live.getField());
      if (!column) continue;
      live.getElement().dataset.column = column.id;
      live.getElement().title = say({ key: column.tip ?? column.title });
    }
  };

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

  // Cells that say what is going on now, or get their marks later, can need more room than when the table was
  // built. They get it, unless the user set the width, and keep it, so nothing moves back and forth.
  const lively = spec.columns.filter(({ cell }) => (cell.kind === "actions" && cell.status) || (cell.kind === "time" && cell.mark) || (cell.kind === "size" && cell.before));
  const widen = (needed: Record<string, number>) => {
    const tight = Object.entries(needed).filter(([id, width]) => layout.widths?.[id] === undefined && width > (natural[id] ?? 0));
    if (!tight.length) return;
    natural = { ...natural, ...Object.fromEntries(tight) };
    quietly(() => { for (const [id, width] of tight) if (id !== main?.id) table.getColumn(id)?.setWidth(width); });
    fitGrowing();
  };
  const makeRoom = () => { if (lively.length) widen(naturalWidths(host, lively, rows, sort.column, rows.length)); };

  const measure = measurer(host);
  const paths = spec.columns.filter((c) => c.cell.kind === "path" || c.cell.kind === "name").map((c) => c.id);
  const cut = () => {
    for (const id of paths) {
      const column = table.getColumn(id);
      if (column && column.isVisible()) cutPaths([...host.querySelectorAll<HTMLElement>(`.tabulator-cell[data-column="${id}"]`)], column.getWidth(), measure);
    }
  };
  // Once a drag or a window resize has come to rest; until then the browser's own "…" stands in.
  let resting: ReturnType<typeof setTimeout> | undefined;
  const cutSoon = () => {
    clearTimeout(resting);
    resting = setTimeout(() => { if (!gone) cut(); }, 60);
  };

  let looking: ReturnType<typeof setTimeout> | undefined;
  const lookSoon = () => {
    clearTimeout(looking);
    looking = setTimeout(() => {
      if (!gone) events.onVisible(table.getRows("visible").filter((r) => !plainOf(r)).map((r) => itemOf(r).row));
    }, REST);
  };

  // A table built before its font arrived was measured in another one, which is often narrower.
  const onFonts = () => {
    if (!built || gone) return;
    widen(measured());
    cutSoon();
  };
  document.fonts.addEventListener("loadingdone", onFonts);

  let size = { width: 0, height: 0 };
  const resized = new ResizeObserver(() => {
    const next = { width: host.clientWidth, height: host.clientHeight };
    // Zero while the tab is in the background: nothing to lay out, and the old size still stands.
    if (!built || !next.width || !next.height) return;
    if (next.height !== size.height) table.redraw();
    if (next.width !== size.width) fitGrowing();
    // The first report only says what is known, and coming back to a tab changes no size.
    if (next.height !== size.height || next.width !== size.width) cutSoon();
    size = next;
    lookSoon();
  });

  table.on("tableBuilt", () => {
    if (gone) return;
    built = true;
    lookSoon();
    size = { width: host.clientWidth, height: host.clientHeight };
    markTitles();
    if (rows !== firstRows) void table.replaceData(items(rows));
    fitGrowing();
    cut();
    resized.observe(host);
    setTimeout(() => { own = false; }, 0);
  });

  table.on("scrollVertical", () => { cutSoon(); lookSoon(); }); // rows drawn on the way
  table.on("dataSorted", () => { if (built) { cutSoon(); lookSoon(); } });
  const picked = () => table.getSelectedRows().map((r) => itemOf(r).row);
  /** The rows that were picked before a menu highlighted another one for itself; null while none did. */
  let lent: string[] | null = null;
  table.on("rowDblClick", (e, row) => {
    if (!plainOf(row) && !(e.target as Element).closest("button")) events.onOpen(itemOf(row).row);
  });
  table.on("rowSelectionChanged", () => { if (!lent) events.onSelect(picked()); });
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
    if (!by) return;
    const isOwn = own; // making room for the arrow is the table's own doing, the click before it wasn't
    const sorted = byId.get(by.field);
    if (built && sorted) widen(naturalWidths(host, [sorted], [], by.field));
    if (isOwn) return;
    const next: Sort = { column: by.field, descending: by.dir === "desc" };
    events.onSort(next);
  });

  const rowAt = (target: EventTarget | null): RowComponent | null => {
    const id = target instanceof Element ? target.closest<HTMLElement>("[data-row]")?.dataset.row : undefined;
    const row = id === undefined ? false : table.getRow(id);
    return row || null;
  };
  /** A menu acts on what is highlighted, so a row outside the selection becomes the selection. */
  const openMenu = (row: RowComponent, at: { x: number; y: number }) => {
    if (plainOf(row)) return;
    if (!row.isSelected()) {
      lent ??= table.getSelectedRows().map((r) => itemOf(r).id);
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
    const row = rowAt(e.target);
    if (!row) return;
    const plain = plainOf(row);
    const button = (e.target as Element).closest<HTMLElement>("[data-action]");
    if (!plain && !button?.dataset.action) return;
    e.stopPropagation(); // the click was for the button, not for picking the row
    if (plain) return plain.run?.();
    if (button?.dataset.action) events.onAction(button.dataset.action, itemOf(row).row, button.closest<HTMLElement>("[data-column]")?.dataset.column ?? "", button.getBoundingClientRect());
  };
  const onMouseDown = (e: MouseEvent) => {
    // Shift picks rows, not the text between them, and a double-click opens the row without marking a word.
    // Text is still marked by dragging over it.
    if ((e.shiftKey || e.detail > 1) && rowAt(e.target)) e.preventDefault();
  };
  const move = (by: number, extend: boolean) => {
    const all = table.getRows("active").filter((r) => !plainOf(r));
    const chosen = table.getSelectedRows();
    const from = chosen.length ? all.indexOf(chosen[chosen.length - 1] as RowComponent) : by > 0 ? -1 : all.length;
    const row = all[Math.min(all.length - 1, Math.max(0, from + by))];
    if (!row) return;
    if (!(extend && spec.select === "many")) table.deselectRow();
    row.select();
    void table.scrollToRow(row, by > 0 ? "bottom" : "top", false).catch(() => { /* already in view */ });
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const page = Math.max(1, Math.floor(host.clientHeight / rowHeight(host)) - 2);
    const steps: Record<string, number> = { ArrowDown: 1, ArrowUp: -1, PageDown: page, PageUp: -page, Home: -Infinity, End: Infinity };
    const [chosen] = table.getSelectedRows();
    const folds = main?.cell.kind === "name" ? main.cell : undefined;
    const branch = chosen && folds?.branch?.(itemOf(chosen).row);
    if (e.key in steps) move(steps[e.key] as number, e.shiftKey);
    else if (chosen && ((e.key === "ArrowRight" && branch === "closed") || (e.key === "ArrowLeft" && branch === "open"))) folds?.toggle?.(itemOf(chosen).row);
    else if (e.key === "Escape" && chosen) table.deselectRow();
    else if (e.key === "Enter" && chosen) events.onOpen(itemOf(chosen).row);
    else if ((e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey)) && chosen) {
      const box = chosen.getElement().getBoundingClientRect();
      openMenu(chosen, { x: box.left + 24, y: box.bottom });
    } else if (e.key === "a" && (e.ctrlKey || e.metaKey) && spec.select === "many") table.selectRow("active");
    else return;
    e.preventDefault();
  };
  /** Something outside the table was pressed, and nothing else has the keyboard: it was meant for the table of the open tab. */
  const isMeantHere = ({ target }: Event): boolean =>
    target instanceof Element && !host.closest("[inert], [role=dialog]") && !target.closest(TYPES) && !document.querySelector(ON_TOP);
  /** Picking everything and letting go of it work on the open tab without a click in its table first. */
  const onPageKey = (e: KeyboardEvent) => {
    const isAll = e.key === "a" && (e.ctrlKey || e.metaKey) && spec.select === "many";
    if ((!isAll && e.key !== "Escape") || e.defaultPrevented || !(e.target instanceof Element) || host.contains(e.target)) return;
    if (isMeantHere(e)) onKeyDown(e);
  };
  /** Marked text goes as it is, but for a path: it is drawn in two parts, and the browser would copy a line break between them. */
  const copyMarked = (e: ClipboardEvent, marked: string) => {
    const whole = marked.replace(/\n(?=[\\/])/g, "");
    if (whole === marked) return;
    e.clipboardData?.setData("text/plain", whole);
    e.preventDefault();
  };
  /** Without marked text, the picked rows are copied. */
  const onCopy = (e: ClipboardEvent) => {
    const isInside = e.target instanceof Node && host.contains(e.target);
    const marked = document.getSelection()?.toString() ?? "";
    if (e.defaultPrevented) return;
    if (marked) {
      if (isInside) copyMarked(e, marked);
      return;
    }
    const chosen = picked();
    if (!chosen.length || !(isInside || isMeantHere(e))) return;
    e.clipboardData?.setData("text/plain", events.onCopy(chosen));
    e.preventDefault();
  };
  document.addEventListener("copy", onCopy);
  host.addEventListener("contextmenu", onContextMenu);
  // Before the engine's own, which picks the row and may draw it again under the click.
  host.addEventListener("click", onClick, true);
  host.addEventListener("mousedown", onMouseDown);
  host.addEventListener("keydown", onKeyDown);
  document.addEventListener("keydown", onPageKey);

  // How far down each set of rows was scrolled, for coming back to it.
  let about = firstAbout;
  const left = new Map<string, number>();
  const holder = () => host.querySelector<HTMLElement>(".tabulator-tableholder");

  /**
   * Whether new values put the rows in another order. A value that only arrived now doesn't count: rows
   * must not jump about while a column fills in under the pointer.
   */
  const isOutOfOrder = (before: readonly Row[], next: readonly Row[]): boolean => {
    const [by] = built && !spec.order ? table.getSorters() : [];
    const column = by && byId.get(by.field);
    if (!column || column.cell.kind === "actions") return false;
    const { value } = column.cell;
    return next.some((row, i) => { const old = before[i] as Row; return typeof value(old) !== "symbol" && sortKey(column, old) !== sortKey(column, row); });
  };
  const sortAgain = () => {
    const [by] = table.getSorters();
    const box = holder();
    const at = box?.scrollTop ?? 0;
    if (by) quietly(() => { table.setSort(by.field, by.dir); });
    if (box) box.scrollTop = at;
  };

  return {
    setRows(next, nextAbout = about) {
      if (next === rows) return;
      const before = rows;
      const moved = nextAbout !== about;
      if (moved) {
        left.set(about, holder()?.scrollTop ?? 0);
        about = nextAbout;
      }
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
        if (isOutOfOrder(before, next)) sortAgain();
        makeRoom();
        cut();
        return;
      }
      const chosen = moved ? [] : table.getSelectedRows().map((r) => itemOf(r).id);
      const old = new Set(before.map(spec.rowId));
      const ids = next.map(spec.rowId);
      // Only rows that open among others arrive; a list that is all new just shows.
      arriving = !moved && ids.some((id) => old.has(id)) ? new Set(ids.filter((id) => !old.has(id))) : new Set();
      quietly(() => {
        void table.replaceData(items(next)).then(() => {
          if (gone) return;
          const still = new Set(ids);
          const kept = chosen.filter((id) => still.has(id));
          if (kept.length) table.selectRow(kept);
          else if (chosen.length) events.onSelect([]);
          const box = holder();
          if (moved && box) box.scrollTop = left.get(about) ?? 0;
          arriving = new Set();
          fitGrowing(); // more or fewer rows bring the scroll bar or take it away
          cut();
          lookSoon();
        });
      });
      widen(measured());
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
        markTitles();
        const by = layout.sort ?? spec.sort;
        table.setSort(by.column, by.descending ? "desc" : "asc");
      });
      cutSoon();
    },
    showSort({ column, descending }) {
      if (built) quietly(() => { table.setSort(column, descending ? "desc" : "asc"); });
    },
    menuClosed() {
      if (!lent) return;
      const before = lent;
      table.deselectRow();
      if (before.length) table.selectRow(before);
      lent = null;
    },
    select(ids) {
      table.deselectRow();
      table.selectRow([...ids]);
    },
    focus: () => host.focus(),
    destroy() {
      gone = true;
      clearTimeout(resting);
      clearTimeout(looking);
      document.fonts.removeEventListener("loadingdone", onFonts);
      resized.disconnect();
      document.removeEventListener("copy", onCopy);
      host.removeEventListener("contextmenu", onContextMenu);
      host.removeEventListener("click", onClick, true);
      host.removeEventListener("mousedown", onMouseDown);
      host.removeEventListener("keydown", onKeyDown);
      document.removeEventListener("keydown", onPageKey);
      table.destroy();
    },
  };
};
