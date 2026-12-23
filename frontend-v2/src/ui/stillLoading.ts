import { createContext, use, useLayoutEffect } from "react";

/** Takes note that a part of the page is still on its way, until what it returns is called. */
export const StillLoading = createContext<() => () => void>(() => () => undefined);

/** For what stands in for something that is still loading: the page waits a little for it before it is shown. */
export function useStillLoading(): void {
  const say = use(StillLoading);
  useLayoutEffect(() => say(), [say]);
}
