import type { ReactNode } from "react";
import { cn } from "./cn";

/** One of a few answers in a panel, with what it means. */
export const Option = ({ on, title, note, onChoose, name }: { on: boolean; title: string; note: ReactNode; onChoose: () => void; name: string }) => (
  <label aria-label={title} className={cn("flex cursor-pointer items-start gap-2 rounded-md border p-2.5", on ? "border-fg" : "border-bd")}>
    <input type="radio" name={name} checked={on} onChange={onChoose} className="mt-0.5" /><span><span className="font-medium">{title}</span><span className="block text-xs text-muted">{note}</span></span>
  </label>
);
