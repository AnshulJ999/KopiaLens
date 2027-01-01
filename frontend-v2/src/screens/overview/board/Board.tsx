import { ArrowDown, ArrowsInLineHorizontal, ArrowsOutLineHorizontal, ArrowUp, DotsSixVertical, Plus, X } from "@phosphor-icons/react";
import { type CSSProperties, type ReactNode, useState } from "react";
import { flushSync } from "react-dom";
import { useTranslation } from "react-i18next";
import { useKeptLayout } from "@/ui/table/layouts";
import { Button, IconButton } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { arranged, type BoardLayout, type CardDefault, moved, stepped } from "./arrange";

export interface BoardCard extends CardDefault {
  title: string;
  /** Beside the title. */
  note?: ReactNode;
  body: ReactNode;
}

const still = window.matchMedia("(prefers-reduced-motion: reduce)");

/** Lets the cards glide to their new places, where the browser can do that. */
function glide(change: () => void): void {
  if (still.matches || !("startViewTransition" in document)) change();
  else document.startViewTransition(() => flushSync(change));
}

/**
 * Cards in one or two columns, in an order, width and choice of the user's own. `name`: under which that is kept.
 * They are dragged, or moved with buttons, which also works by touch and keyboard.
 */
export function Board({ name, cards, arranging, onDone }: { name: string; cards: readonly BoardCard[]; arranging: boolean; onDone: () => void }) {
  const { t } = useTranslation(["overview", "common"]);
  const [layout, keep] = useKeptLayout<BoardLayout>(name);
  const [drag, setDrag] = useState<{ id: string; over: string } | null>(null);
  const placed = arranged(cards, layout);
  const change = (part: (now: BoardLayout | null) => Partial<BoardLayout>) => glide(() => keep((now) => ({ ...now, version: 1, ...part(now) })));
  const show = (id: string, shown: boolean) => change((now) => ({ shown: { ...now?.shown, [id]: shown } }));
  const drop = () => {
    if (drag && drag.id !== drag.over) change((now) => ({ order: moved(arranged(cards, now).map((c) => c.id), drag.id, drag.over) }));
    setDrag(null);
  };
  const seen = placed.filter((c) => c.shown);
  const left = placed.filter((c) => !c.shown);
  const titleOf = (id: string) => cards.find((c) => c.id === id)?.title ?? id;

  return (
    <div className="@container space-y-3">
      {arranging && (
        <div role="toolbar" aria-label={t("overview:arrange.label")} data-testid="arrange-bar" className="flex flex-wrap items-center gap-2 rounded-lg border border-dashed border-bd bg-surface2 px-3 py-2">
          <span className="text-xs text-muted touch:hidden">{t("overview:arrange.hint")}</span>
          {left.map(({ id }) => <Button key={id} icon={Plus} title={t("overview:arrange.add")} onClick={() => show(id, true)}>{titleOf(id)}</Button>)}
          <span className="flex-1" />
          <Button look="quiet" disabled={!layout} onClick={() => glide(() => keep(() => null))}>{t("overview:arrange.reset")}</Button>
          <Button look="primary" data-testid="arrange-done" onClick={onDone}>{t("common:done")}</Button>
        </div>
      )}
      <div className="grid grid-cols-1 items-start gap-3 @3xl:grid-cols-2">
        {seen.map(({ id, wide }, i) => {
          const card = cards.find((c) => c.id === id);
          return card && (
            <div key={id} data-testid={`card-${id}`} style={{ viewTransitionName: `card-${id}` } as CSSProperties} draggable={arranging}
              onDragStart={(e) => { e.dataTransfer.effectAllowed = "move"; setDrag({ id, over: id }); }}
              onDragOver={(e) => { if (!drag) return; e.preventDefault(); if (drag.over !== id) setDrag({ ...drag, over: id }); }}
              onDrop={(e) => { e.preventDefault(); drop(); }}
              onDragEnd={() => setDrag(null)}
              className={cn("kl-card min-w-0 rounded-lg border border-bd bg-surface", arranging && "cursor-grab", wide && "@3xl:col-span-2", drag?.id === id && "opacity-50", drag && drag.over === id && drag.id !== id && "ring-2 ring-fg")}>
            <section aria-labelledby={`card-${id}`}>
              <header className="kl-card-head flex min-h-10 items-center gap-2 px-3.5 pt-2.5">
                {arranging && <DotsSixVertical size={16} weight="bold" className="-ml-1.5 shrink-0 text-muted touch:hidden" />}
                <h2 id={`card-${id}`} className="text-sm font-semibold">{card.title}</h2>
                {card.note && <span className="min-w-0 truncate text-xs text-muted">{card.note}</span>}
                {arranging && (
                  <span className="ml-auto flex">
                    <IconButton icon={ArrowUp} label={t("overview:arrange.earlier")} disabled={i === 0} onClick={() => change((now) => ({ order: stepped(arranged(cards, now), id, -1) }))} />
                    <IconButton icon={ArrowDown} label={t("overview:arrange.later")} disabled={i === seen.length - 1} onClick={() => change((now) => ({ order: stepped(arranged(cards, now), id, 1) }))} />
                    <IconButton icon={wide ? ArrowsInLineHorizontal : ArrowsOutLineHorizontal} label={t(wide ? "overview:arrange.half" : "overview:arrange.full")} className="hidden @3xl:inline-flex" onClick={() => change((now) => ({ wide: { ...now?.wide, [id]: !wide } }))} />
                    <IconButton icon={X} label={t("overview:arrange.hide")} onClick={() => show(id, false)} />
                  </span>
                )}
              </header>
              {/* While cards are arranged, a click must not lead away. */}
              <div inert={arranging} className="px-3.5 pt-1.5 pb-3.5">{card.body}</div>
            </section>
            </div>
          );
        })}
      </div>
    </div>
  );
}
