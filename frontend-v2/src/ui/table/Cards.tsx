import { ArrowUp, DotsThree } from "@phosphor-icons/react";
import { type ReactNode, useEffect, useEffectEvent, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { nameOf, parentOf, separatorOf } from "@/format/paths";
import { say } from "@/text/text";
import { cn } from "@/ui/cn";
import { ItemIcon } from "@/ui/icons/fileIcon";
import { Loading } from "@/ui/Loading";
import { ActionMenu } from "@/ui/menu/ActionMenu";
import { testId } from "@/ui/testids";
import { cellText, inOrder, withChoices } from "./cells";
import type { Column, Pill, Tone } from "./columns";
import { useLayout } from "./layouts";
import type { TableProps } from "./Table";

const TONE: Record<Tone, string> = { neutral: "", ok: "text-ok", warn: "text-warn", danger: "text-danger", accent: "text-accent" };
const REST = 150;

/** What is going on with a row: its status, and marks such as "overdue". */
const newsOf = <Row,>(columns: readonly Column<Row>[], row: Row): Pill[] =>
  columns.flatMap(({ cell }) => (cell.kind === "actions" ? cell.status?.(row) : cell.kind === "time" ? cell.mark?.(row) : cell.kind === "name" ? cell.pill?.(row) : null) ?? []);

/** The folder of a file or folder that is listed by its whole path; it gets a line of its own under the name. */
function folderIn<Row>(columns: readonly Column<Row>[], row: Row): string {
  const listed = columns.find(({ cell, card }) => card === "title" && cell.kind === "name");
  return (listed && parentOf(cellText(listed.cell, row))) ?? "";
}

/**
 * The name of a row: a file's own name, since its folder stands below. A source's path is its name, so
 * that stays whole; a long one gives up its middle and keeps the last folder that tells it from others.
 */
function Title<Row>({ column: { cell }, row }: { column: Column<Row>; row: Row }): ReactNode {
  const text = cellText(cell, row);
  const at = text.lastIndexOf(separatorOf(text));
  const isPath = at > 0 && at < text.length - 1;
  if (cell.kind === "name") return <>{!cell.bare?.(row) && <ItemIcon path={text} folder={cell.folder(row)} />}<span className="truncate">{parentOf(text) ? nameOf(text) : text}</span></>;
  return <span className="flex min-w-0">{isPath && <span className="shrink-[1000] truncate">{text.slice(0, at)}</span>}<span className={cn("truncate", isPath && "max-w-full shrink-0")}>{isPath ? text.slice(at) : text}</span></span>;
}

/** Says which rows are on screen, once scrolling rests. */
function useVisible<Row>(rows: readonly Row[], rowId: (row: Row) => string, onVisible: ((rows: Row[]) => void) | undefined) {
  const box = useRef<HTMLDivElement>(null);
  const tell = useEffectEvent((all: readonly Row[]) => {
    const { top = 0, bottom = 0 } = box.current?.getBoundingClientRect() ?? {};
    const seen = new Set([...box.current?.querySelectorAll<HTMLElement>("[data-row]") ?? []].flatMap((e) => {
      const at = e.getBoundingClientRect();
      return at.bottom > top && at.top < bottom ? [e.dataset.row ?? ""] : [];
    }));
    onVisible?.(all.filter((row) => seen.has(rowId(row))));
  });
  const wanted = onVisible !== undefined;
  useEffect(() => {
    const element = box.current;
    if (!element || !wanted) return;
    let timer = setTimeout(tell, REST, rows);
    const later = () => { clearTimeout(timer); timer = setTimeout(tell, REST, rows); };
    element.addEventListener("scroll", later);
    return () => { clearTimeout(timer); element.removeEventListener("scroll", later); };
  }, [rows, wanted]);
  return box;
}

/** A table on a phone: one card per row, with the columns that name a place on it. */
export function Cards<Row>({ spec, rows, may, onVisible, sort: given, empty, waiting }: TableProps<Row>) {
  const { t } = useTranslation(["common"]);
  const [layout] = useLayout(spec.id);
  const [menu, setMenu] = useState<{ row: Row; at: { x: number; y: number } } | null>(null);
  const box = useVisible(rows, spec.rowId, onVisible);
  const columns = withChoices(spec.columns, layout);
  const place = (where: "title" | "value" | "note") => columns.filter((c) => c.card === where);
  const shown = spec.order ? rows : inOrder(rows, spec.columns, given ?? layout.sort ?? spec.sort);
  return (
    <div ref={box} className={cn("min-h-0 flex-1 overflow-auto", waiting && "kl-waiting")} data-testid={testId.table(spec.id)}>
      {rows.every((row) => spec.plain?.(row)) && !waiting && <div className="mt-10 text-center text-sm text-muted">{empty ?? say({ key: spec.empty })}</div>}
      {!rows.length && waiting && <Loading />}
      <ul className="flex flex-col gap-2 pb-2">
        {shown.map((row) => {
          const id = spec.rowId(row);
          const plain = spec.plain?.(row);
          const folder = plain ? "" : folderIn(columns, row);
          if (plain) {
            return (
              <li key={id}>
                <button type="button" disabled={!plain.run} onClick={plain.run} className="flex min-h-11 w-full items-center gap-2 rounded-lg px-3 text-left text-sm text-muted">
                  {plain.icon === "up" && <ArrowUp size={16} />}{plain.text}
                </button>
              </li>
            );
          }
          return (
            <li key={id} data-row={id} className={cn("flex items-stretch rounded-lg border border-bd bg-surface [contain-intrinsic-size:auto_4rem] [content-visibility:auto]", spec.faded?.(row) && "kl-faded")}>
              <button type="button" onClick={() => spec.open?.(row)} className="grid min-w-0 flex-1 grid-cols-[1fr_auto] gap-x-3 gap-y-0.5 py-2.5 pl-3 text-left last:pr-3">
                <span className="flex min-w-0 items-center gap-1.5 text-sm font-medium" translate="no">{place("title").map((c) => <Title key={c.id} column={c} row={row} />)}</span>
                <span className="text-sm tabular-nums">{place("value").map((c) => c.cardText?.(row) ?? cellText(c.cell, row)).join(" ")}</span>
                {folder && <span translate="no" className="col-span-2 truncate text-xs text-muted">{folder}</span>}
                <span className="col-span-2 truncate text-xs text-muted">
                  {place("note").map((c) => c.cardText?.(row) ?? cellText(c.cell, row)).filter(Boolean).join(" · ")}
                  {newsOf(columns, row).map((n) => <span key={n.label} className={TONE[n.tone]}> · {n.label}</span>)}
                </span>
              </button>
              {spec.actions.length > 0 && (
                <button type="button" aria-label={t("common:moreActions")} className="grid w-11 shrink-0 place-items-center text-muted"
                  onClick={(e) => { const at = e.currentTarget.getBoundingClientRect(); setMenu({ row, at: { x: at.right, y: at.bottom } }); }}>
                  <DotsThree size={20} weight="bold" />
                </button>
              )}
            </li>
          );
        })}
      </ul>
      <ActionMenu at={menu?.at ?? null} things={menu ? [menu.row] : []} actions={spec.actions} may={may} onClose={() => setMenu(null)} />
    </div>
  );
}
