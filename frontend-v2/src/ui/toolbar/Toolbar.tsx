import { CaretDown, DotsThree, type Icon, X } from "@phosphor-icons/react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Button, type ButtonLook } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { ask } from "@/ui/confirm/confirm";
import { FitParts } from "@/ui/fit/FitParts";
import { useFit } from "@/ui/fit/useFit";
import { DropMenu } from "@/ui/menu/DropMenu";
import type { MenuEntry } from "@/ui/menu/entries";
import { Check, LateInput, Segments } from "@/ui/parts";
import { ProTag } from "@/ui/pro";
import { planToolbar } from "./plan";

interface Common {
  id: string;
  /** Order of leaving into "…" when the row gets tight, the lowest first. Left out, it always stays. */
  leaves?: number;
  /** At the end of the row rather than its start. */
  end?: boolean;
  tip?: string | undefined;
  testId?: string;
  /** Takes the room the others leave, and needs at least this much, in rem; `most` is where it stops. */
  least?: number;
  most?: number;
  /** What stands in its place before anything has to leave. */
  short?: ReactNode;
}

/** One thing in a toolbar. Described rather than drawn, because it also has to work as a menu entry. */
export type ToolItem = Common & (
  | { button: string; icon?: Icon; iconOnly?: boolean; look?: ButtonLook; busy?: boolean; off?: string | null; on?: boolean; /** The mark of a Pro feature. */ pro?: boolean; /** One of several filters that can be on together. */ chip?: boolean; run: () => void }
  /** `undo`: it stands on something else than usual, so it is marked, and a cross beside it takes it back. */
  | { menu: string; tone?: "warn" | "danger" | undefined; undo?: { label: string; testId: string; run: () => void } | undefined; entries: MenuEntry[] }
  /** One of a few: shows the one that is on, or all of them side by side. */
  | { choice: string; value: string; choices: readonly { id: string; label: string; tip?: string; off?: boolean }[]; onChoose: (id: string) => void; beside?: boolean; wide?: boolean; before?: string }
  /** On or off. */
  | { check: string; on: boolean; off?: string | null; set: (on: boolean) => void }
  /** Something to type, passed on once the typing stops. `label` is its name in the menu. */
  | { field: string; label: string; value: string; hint?: string; width: string; set: (text: string) => void }
  /** A figure. In the menu it stands as a line of text. */
  | { info: ReactNode; text: string }
  /** Anything else, such as a search box or a "?". It never leaves. */
  | { node: ReactNode }
);

const MARKED = "border-accent-bd bg-accent-bg font-medium text-accent";
const TONE = { warn: "border-warn-bd text-warn", danger: "border-danger text-danger" } as const;
const choicesOf = (item: Extract<ToolItem, { choice: string }>): MenuEntry[] =>
  item.choices.map(({ id, label, off, tip }) => ({ id, label, checked: id === item.value, off: off ? tip ?? label : null, run: () => item.onChoose(id) }));

/** An item as it stands in the row. `copy`: for measuring, so without what it opens. */
function Item({ item, copy }: { item: ToolItem; copy?: boolean }): ReactNode {
  if ("node" in item) return item.node;
  if ("info" in item) return <span title={item.tip} className="shrink-0 text-xs whitespace-nowrap text-muted">{item.info}</span>;
  const named = copy ? {} : { "data-testid": item.testId, title: item.tip };
  if ("check" in item) {
    return (
      <span {...named} title={item.off ?? item.tip} className={cn("shrink-0 whitespace-nowrap", item.off && "opacity-45")}>
        <Check checked={item.on} disabled={!!item.off} onChange={(e) => item.set(e.target.checked)} className="gap-1.5">{item.check}</Check>
      </span>
    );
  }
  if ("field" in item) {
    return <LateInput {...named} value={item.value} onCommit={item.set} placeholder={item.hint} aria-label={item.label} spellCheck={false} className={cn("h-(--ctl-h) shrink-0 bg-surface text-xs", item.width)} />;
  }
  if ("button" in item) {
    const { button, icon, iconOnly, look, busy, off, on, run } = item;
    return (
      <Button {...named} title={off ?? item.tip} look={look ?? "normal"} disabled={!!off || !!busy} aria-pressed={on} aria-label={iconOnly ? button : undefined} onClick={run}
        className={cn(iconOnly && "w-(--ctl-h) px-0", item.chip && "h-6 rounded-full text-(length:--fs-xs) text-muted", on && "border-fg bg-sel", item.chip && on && "font-medium text-fg", busy && "[&_svg]:animate-spin")} {...(icon && { icon })}>
        {!iconOnly && button}{item.pro && <ProTag />}
      </Button>
    );
  }
  if ("choice" in item && item.beside) return <Segments {...named} tall label={item.choice} value={item.value} choices={item.choices} onChoose={item.onChoose} />;
  const undo = "menu" in item ? item.undo : undefined;
  const face = "menu" in item
    ? <Button {...named} className={cn(item.tone && TONE[item.tone], undo && `rounded-r-none ${MARKED}`)}><span className="max-w-64 truncate">{item.menu}</span><CaretDown size={12} className="text-muted" /></Button>
    : <Button {...named} aria-label={item.choice}><span className={cn("truncate", item.wide ? "max-w-72" : "max-w-56")}>{item.choices.find((c) => c.id === item.value)?.label ?? item.value}</span><CaretDown size={12} className="text-muted" /></Button>;
  const drawn = copy ? face : <DropMenu button={face} entries={"menu" in item ? item.entries : choicesOf(item)} />;
  if (undo) {
    return (
      <span className="inline-flex shrink-0">
        {drawn}<Button {...(!copy && { "data-testid": undo.testId })} title={undo.label} aria-label={undo.label} onClick={undo.run} className={cn("-ml-px w-7 rounded-l-none px-0", MARKED)}><X size={12} weight="bold" /></Button>
      </span>
    );
  }
  return "choice" in item && item.before ? <span className="inline-flex shrink-0 items-center gap-1.5 text-xs"><span className="text-muted">{item.before}</span>{drawn}</span> : drawn;
}

const asEntry = (item: ToolItem): MenuEntry[] => {
  if ("button" in item) return [{ id: item.id, label: item.button, icon: item.icon, off: item.off, testId: item.testId, pro: item.pro, danger: item.look?.startsWith("danger"), run: item.run, ...(item.on !== undefined && { checked: item.on }) }];
  if ("menu" in item) return [{ id: item.id, label: item.menu, more: item.entries, testId: item.testId }];
  if ("choice" in item) return [{ id: item.id, label: item.choice, more: choicesOf(item), testId: item.testId }];
  if ("check" in item) return [{ id: item.id, label: item.check, off: item.off, testId: item.testId, checked: item.on, run: () => item.set(!item.on) }];
  if ("field" in item) {
    const change = async () => {
      const answer = await ask({ title: item.label, input: { label: item.tip ?? item.label, value: item.value, ...(item.hint && { placeholder: item.hint }) }, confirm: item.field });
      if (answer) item.set(answer.value.trim());
    };
    return [{ id: item.id, label: item.value ? `${item.label}: ${item.value}` : `${item.label}…`, testId: item.testId, run: () => void change() }];
  }
  return "info" in item ? [{ id: item.id, label: item.text, off: item.tip ?? item.text, run: () => { /* only says something */ } }] : [];
};

/** The row above a table. It is always one row: what doesn't fit moves into "…", in the order `leaves` gives. */
export function Toolbar({ items, menu = [], label }: { items: readonly ToolItem[]; menu?: readonly MenuEntry[]; label: string }) {
  const { t } = useTranslation("common");
  const [fit, row] = useFit();
  const { folded, shortened } = planToolbar(fit, items, menu.length > 0);
  const shown = items.filter(({ id }) => !folded.has(id));
  const entries: MenuEntry[] = [...items.filter(({ id }) => folded.has(id)).flatMap(asEntry), "line", ...menu];
  const more = <Button aria-label={t("more")} title={t("more")} className="w-(--ctl-h) px-0"><DotsThree size={18} weight="bold" /></Button>;
  const draw = (at: "start" | "end") => shown.filter((i) => !!i.end === (at === "end")).map((item) => (
    item.least ? <div key={item.id} className="min-w-0 grow-[999] basis-0" style={{ maxWidth: item.most && `${item.most}rem` }}><Item item={item} /></div>
      : shortened.has(item.id) ? <span key={item.id} className="inline-flex shrink-0">{item.short}</span> : <Item key={item.id} item={item} />));
  // Clipped sideways: what has just appeared or changed is measured before the next paint, and must not widen the page until then.
  return (
    <div ref={row} role="toolbar" aria-label={label}
      className={cn("relative flex min-h-(--ctl-h) shrink-0 items-center gap-1.5 overflow-x-clip [overflow-clip-margin:4px]", !fit.room && "invisible")}>
      {draw("start")}
      {!shown.some((i) => i.least && !i.most && !i.end) && <span className="-ml-1.5 flex-1" />}
      {draw("end")}
      {(menu.length > 0 || folded.size > 0) && <DropMenu align="end" entries={entries} button={more} />}
      <FitParts>
        {items.map((item) => (item.least ? <span key={item.id} data-fit={`item:${item.id}`} style={{ width: `${item.least}rem` }} />
          : <span key={item.id} data-fit={`item:${item.id}`} className="inline-flex"><Item item={item} copy /></span>))}
        {items.map((item) => item.short && <span key={item.id} data-fit={`short:${item.id}`} className="inline-flex">{item.short}</span>)}
        <span data-fit="more">{more}</span>
      </FitParts>
    </div>
  );
}
