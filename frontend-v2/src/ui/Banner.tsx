import type { ReactNode } from "react";
import { cn } from "./cn";

const TONE = { plain: "border-bd bg-surface2", warn: "border-warn-bd bg-warn-bg", danger: "border-danger bg-danger-bg" } as const;

/** A lasting problem, or something to know about the whole page, with what can be done about it. */
export const Banner = ({ tone = "warn", title, note, children, ...rest }: {
  tone?: keyof typeof TONE; title: ReactNode; note?: ReactNode; children?: ReactNode; "data-testid"?: string;
}) => (
  <div role={tone === "plain" ? "note" : "alert"} {...rest} className={cn("kl-arrive flex flex-wrap items-center gap-x-3 gap-y-2 rounded-md border px-4 py-2.5 text-sm", TONE[tone])}>
    <div className="min-w-48 flex-1"><p className="font-medium">{title}</p>{note && <p className="text-xs break-words text-muted">{note}</p>}</div>
    {children}
  </div>
);
