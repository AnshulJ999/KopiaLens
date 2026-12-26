import { Fragment } from "react";
import { cn } from "./cn";

/** A path that is never cut: a long one goes on in the next line, after a separator where it can. */
export const Whole = ({ children: text, className }: { children: string; className?: string }) => (
  <span className={cn("min-w-0 [overflow-wrap:anywhere]", className)}>{text.split(/(?<=[\\/])/).map((part, i) => <Fragment key={i}>{part}<wbr /></Fragment>)}</span>
);
