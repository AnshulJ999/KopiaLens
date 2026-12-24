import { createContext, use } from "react";

/**
 * What a built tab is there for: the one on screen, one that loads before anybody opens it, or one kept
 * ready behind the open one.
 */
export type TabUse = "open" | "ahead" | "kept";

/** Outside the tabs, everything is open. */
export const TabUsed = createContext<TabUse>("open");
export const useTabUse = (): TabUse => use(TabUsed);
export const useTabOpen = (): boolean => use(TabUsed) === "open";
