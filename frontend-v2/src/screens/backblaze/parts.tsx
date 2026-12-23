import { useQuery } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { i18next } from "@/text/i18n";
import { appQuery } from "@/data/app";
import * as format from "@/format/format";
import { cn } from "@/ui/cn";
import type { MenuEntry } from "@/ui/menu/entries";
import { tableEntries } from "@/ui/table/menu";
import type { Pill, TableSpec } from "@/ui/table/columns";

/** One of Backblaze's pages: parts under each other, scrolling together when they don't fit. */
export const Page = ({ className, children }: { className?: string; children: ReactNode }) => (
  <section className={cn("flex h-full flex-col gap-3 overflow-auto", className)}>{children}</section>
);

/** A few figures side by side, each with its name above it. */
export const Figures = ({ of, className }: { of: readonly { id: string; name: string; value: ReactNode; tip?: string; warn?: boolean }[]; className?: string }) => (
  <dl className={cn("grid shrink-0 gap-2", className)}>
    {of.map(({ id, name, value, tip, warn }) => (
      <div key={id} title={tip} data-field={id} className={cn("rounded border p-2", warn ? "border-warn-bd" : "border-bd-soft")}>
        <dt className="text-[0.625rem] text-muted uppercase">{name}</dt><dd className="font-medium tabular-nums">{value}</dd>
      </div>
    ))}
  </dl>
);

export const Heading = ({ title, note, className, children }: { title: string; note?: ReactNode; className?: string; children?: ReactNode }) => (
  <div className={cn("flex shrink-0 flex-wrap items-baseline gap-x-2 text-sm", className)}><h2 className="font-medium">{title}</h2>{note && <span className="text-xs text-muted">{note}</span>}{children}</div>
);

/** A table as one part of a page: as tall as its rows, between two heights in rem. Cards on a phone take what they need. */
export const TableBox = ({ rows, least, most, children }: { rows: number; least: number; most?: number; children: ReactNode }) => (
  <div style={{ "--rows": rows + 1, "--least": `${least}rem`, "--most": most ? `${most}rem` : "none" } as React.CSSProperties}
    className="flex h-[calc(var(--rows)*(var(--row-line)+2*var(--cell-py)+1px)+0.5rem)] max-h-(--most) min-h-(--least) shrink-0 flex-col phone:h-auto phone:max-h-none phone:min-h-0">
    {children}
  </div>
);

export type BackupState = "backed" | "excluded" | "mixed" | "drive";
export const statePill = (state: BackupState): Pill => ({
  label: i18next.t(`backblaze:state.${state}`),
  tone: ({ backed: "ok", excluded: "danger", mixed: "warn", drive: "neutral" } as const)[state],
});

/** "2,604 files", for a card, where no title says what the number counts. */
export const filesText = (count: number): string => i18next.t("backblaze:filesOnly", { count, n: format.count(count) });

/** The entries every table's "…" has: its rows as a file, and its layout. */
export function useTableEntries<Row>(repo: string, spec: TableSpec<Row>, rows: readonly Row[], name: string): MenuEntry[] {
  const { data: record } = useQuery({ ...appQuery, select: (s) => s.repos.find((r) => r.id === repo) });
  const { exportCsv, layout } = tableEntries(spec, rows, { name, repo: record });
  return [exportCsv, "line", layout];
}
