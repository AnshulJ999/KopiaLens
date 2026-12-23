import { useSyncExternalStore } from "react";

const root = document.documentElement;
const follow = (changed: () => void) => {
  const watch = new MutationObserver(changed);
  watch.observe(root, { attributeFilter: ["class"] });
  return () => watch.disconnect();
};

/** Whether the page is dark now, whichever theme or system setting made it so. */
export const useIsDark = (): boolean => useSyncExternalStore(follow, () => root.classList.contains("dark"));
