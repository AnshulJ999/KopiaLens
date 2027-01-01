import type { ReactNode } from "react";

/**
 * The hidden copy a row is measured by (useFit). Its parts carry `data-fit` names. It goes last in the
 * row, so that looking something up by name finds the visible one first.
 */
export const FitParts = ({ children }: { children: ReactNode }) => (
  <div data-parts aria-hidden inert className="pointer-events-none invisible absolute top-0 left-0 flex h-0 w-max overflow-hidden whitespace-nowrap">
    {children}
  </div>
);
