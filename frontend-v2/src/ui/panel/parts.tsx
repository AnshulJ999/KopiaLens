import { Tabs } from "@base-ui/react/tabs";
import type { ComponentProps, ReactNode } from "react";
import { Help } from "@/ui/Help";
import { cn } from "@/ui/cn";

/** A part of a panel with its name, how much is in it, and what can be done with all of it. */
export const Section = ({ title, count, actions, children, ...rest }: { title: ReactNode; count?: ReactNode; actions?: ReactNode; children: ReactNode; id?: string; "data-testid"?: string }) => (
  <section {...rest} className="flex flex-col gap-1.5">
    <div className="flex min-h-5 flex-wrap items-center gap-x-2 gap-y-1 text-(length:--fs-sm)">
      <h3 className="font-semibold">{title}</h3>{count !== undefined && <span className="text-muted">{count}</span>}
      {actions && <span className="ml-auto flex gap-1.5">{actions}</span>}
    </div>
    {children}
  </section>
);

/** Things under one another. It scrolls by itself after a few, unless it is `whole`. */
export const List = ({ whole, className, ...rest }: ComponentProps<"ul"> & { whole?: boolean }) => (
  <ul {...rest} className={cn("overflow-auto rounded-md border border-bd bg-surface text-[0.71875rem]", !whole && "max-h-33 phone:max-h-60", className)} />
);

const ROW = "flex w-full items-center gap-2 px-2 py-1 text-left";
/** One of them; with `onClick` all of it is a button. */
export const ListRow = ({ onClick, className, children, ...rest }: { onClick?: (() => void) | undefined; className?: string; children: ReactNode; title?: string | undefined; "data-testid"?: string }) => (
  <li className="border-b border-bd last:border-b-0 even:bg-surface2">
    {onClick ? <button type="button" {...rest} onClick={onClick} className={cn(ROW, "hover:bg-hover touch:min-h-11", className)}>{children}</button> : <div {...rest} className={cn(ROW, className)}>{children}</div>}
  </li>
);

/** Facts in a list, one per line. */
export const FactList = ({ rows }: { rows: readonly (readonly [name: string, value: ReactNode])[] }) => (
  <List whole>
    {rows.map(([name, value]) => <ListRow key={name}><span className="w-32 shrink-0 text-muted phone:w-28">{name}</span><span className="min-w-0 flex-1 break-words">{value}</span></ListRow>)}
  </List>
);

const CARD = { plain: "border-bd bg-surface2", ok: "border-ok-bd bg-ok-bg text-ok", warn: "border-warn-bd bg-warn-bg text-warn", danger: "border-danger-bd bg-danger-bg text-danger" } as const;

/** A panel's main figures side by side; two in a row when there is little room. */
export const Cards = ({ children, five, three }: { children: ReactNode; five?: boolean; three?: boolean }) => (
  <dl className={cn("grid grid-cols-2 gap-2 @lg:grid-cols-4", five && "@lg:grid-cols-5", three && "@lg:grid-cols-3")}>{children}</dl>
);
export const Card = ({ name, value, below, tip, look = "plain", field }: { name: ReactNode; value: ReactNode; below?: ReactNode; tip?: string | undefined; look?: keyof typeof CARD; field?: string }) => (
  <div title={tip} data-field={field} className={cn("min-w-0 rounded-md border px-2.5 py-2", CARD[look])}>
    <dt className={cn("truncate text-(length:--fs-xs)", look === "plain" && "text-muted")}>{name}</dt>
    <dd className="mt-0.5 truncate text-(length:--fs-lg) font-semibold tabular-nums">{value}</dd>
    {below && <dd className="mt-px truncate text-(length:--fs-xs) text-muted tabular-nums">{below}</dd>}
  </div>
);

/** Tabs inside a panel. `children` draws the open one. */
export function PanelTabs<T extends string>({ value, tabs, onChange }: { value: T; tabs: readonly { id: T; label: string }[]; onChange: (id: T) => void }) {
  return (
    <Tabs.Root value={value} onValueChange={(next: T) => onChange(next)}>
      <Tabs.List className="flex gap-0.5 overflow-x-auto border-b border-bd px-4">
        {tabs.map(({ id, label }) => (
          <Tabs.Tab key={id} value={id} data-testid={`subtab-${id}`}
            className="shrink-0 border-b-2 border-transparent px-3 py-1.75 text-[0.78125rem] whitespace-nowrap text-muted -outline-offset-2 data-active:border-fg data-active:font-semibold data-active:text-fg touch:py-3">{label}</Tabs.Tab>
        ))}
      </Tabs.List>
    </Tabs.Root>
  );
}

/** A short coloured word. */
export const Pill = ({ tone, tip, children }: { tone?: "ok" | "warn" | "danger" | "accent" | undefined; tip?: string | undefined; children: ReactNode }) => (
  <span title={tip} className={cn("kl-pill shrink-0", tone && `kl-${tone}`)}>{children}</span>
);

/** A title's own explanation, for a figure that needs one. */
export const Explained = ({ children, help }: { children: ReactNode; help: ReactNode }) => <span className="inline-flex items-center gap-1">{children}<Help>{help}</Help></span>;
