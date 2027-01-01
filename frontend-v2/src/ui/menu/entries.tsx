import { Menu } from "@base-ui/react/menu";
import { CaretRight, Check, type Icon } from "@phosphor-icons/react";
import type { ReactNode } from "react";
import { cn } from "@/ui/cn";
import { ProTag } from "@/ui/pro";

export const MENU_POPUP = "kl-pop max-h-(--available-height) max-w-[min(28rem,var(--available-width))] min-w-48 overflow-auto rounded-lg border border-bd bg-surface py-1 text-sm shadow-lg outline-none";
export const MENU_ITEM = "flex cursor-default items-center gap-2 px-3 py-1.5 outline-none select-none data-disabled:opacity-50 data-highlighted:bg-hover data-popup-open:bg-hover touch:py-2.5";

/** A menu as data, so the same entries can stand in a toolbar's "…", a right-click menu or a button's list. */
export type MenuEntry =
  | {
    id: string;
    label: string;
    icon?: Icon | undefined;
    danger?: boolean | undefined;
    /** Why it can't be used now: it is greyed and says so. */
    off?: string | null | undefined;
    /** One of a set of choices, or something that is on or off. */
    checked?: boolean | undefined;
    /** A figure at the end of its line. */
    aside?: string | undefined;
    testId?: string | undefined;
    /** It is part of Pro, which this licence isn't. */
    pro?: boolean | undefined;
    run: () => void;
  }
  | { more: MenuEntry[]; id: string; label: string; icon?: Icon | undefined; off?: string | null | undefined; testId?: string | undefined }
  | { heading: string }
  | "line";

const isLine = (e: MenuEntry | undefined) => e === "line";
const isHeading = (e: MenuEntry | undefined) => typeof e === "object" && "heading" in e;

/** Lines and headings only stand where there is something on both sides, or under them. */
const tidy = (entries: readonly MenuEntry[]): MenuEntry[] => {
  const full = entries.filter((e, i) => !isHeading(e) || (entries[i + 1] !== undefined && !isLine(entries[i + 1]) && !isHeading(entries[i + 1])));
  return full.filter((e, i) => !isLine(e) || (i > 0 && !isLine(full[i - 1]) && full.slice(i + 1).some((later) => !isLine(later))));
};

const Pictured = ({ icon: Icon, children }: { icon?: Icon | undefined; children: ReactNode }) => (
  <>{Icon && <Icon size={16} className="shrink-0 opacity-70" />}<span className="flex-1">{children}</span></>
);

export function MenuEntries({ entries }: { entries: readonly MenuEntry[] }) {
  return tidy(entries).map((entry, i) => {
    if (entry === "line") return <Menu.Separator key={`line-${String(i)}`} className="my-1 h-px bg-bd-soft" />;
    if ("heading" in entry) return <div key={entry.heading} className="px-3 pt-1 pb-1.5 text-(length:--fs-xs) text-muted">{entry.heading}</div>;
    const { id, label, icon, off, testId } = entry;
    const common = { "data-testid": testId, disabled: !!off, title: off ?? undefined };
    if ("more" in entry) {
      return (
        <Menu.SubmenuRoot key={id}>
          <Menu.SubmenuTrigger openOnHover delay={150} {...common} className={MENU_ITEM}><Pictured icon={icon}>{label}</Pictured><CaretRight size={12} className="text-muted" /></Menu.SubmenuTrigger>
          <Menu.Portal><Menu.Positioner className="z-50" collisionPadding={8}><Menu.Popup className={MENU_POPUP}><MenuEntries entries={entry.more} /></Menu.Popup></Menu.Positioner></Menu.Portal>
        </Menu.SubmenuRoot>
      );
    }
    if (entry.checked !== undefined) {
      return (
        <Menu.CheckboxItem key={id} {...common} checked={entry.checked} closeOnClick onCheckedChange={entry.run} className={MENU_ITEM}>
          <span className="grid w-4 shrink-0 place-items-center text-ok"><Menu.CheckboxItemIndicator><Check size={14} /></Menu.CheckboxItemIndicator></span>
          {entry.aside ? <><span className="flex-1">{label}</span><span className="pl-6 text-xs text-muted tabular-nums">{entry.aside}</span></> : label}
          {entry.pro && <ProTag />}
        </Menu.CheckboxItem>
      );
    }
    return <Menu.Item key={id} {...common} onClick={entry.run} className={cn(MENU_ITEM, entry.danger && "text-danger")}><Pictured icon={icon}>{label}</Pictured>{entry.pro && <ProTag />}</Menu.Item>;
  });
}
