import type { ReactNode } from "react";

/** A table as one part of a page: as tall as its rows, between two heights in rem. Cards on a phone take what they need. */
export const TableBox = ({ rows, least, most, children }: { rows: number; least: number; most?: number; children: ReactNode }) => (
  <div style={{ "--rows": rows + 1, "--least": `${least}rem`, "--most": most ? `${most}rem` : "none" } as React.CSSProperties}
    className="flex h-[calc(var(--rows)*(var(--row-line)+2*var(--cell-py)+1px)+0.5rem)] max-h-(--most) min-h-(--least) shrink-0 flex-col phone:h-auto phone:max-h-none phone:min-h-0">
    {children}
  </div>
);
