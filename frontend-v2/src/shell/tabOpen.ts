import { createContext, use } from "react";

/** False inside a tab that is kept ready behind the open one: it should not ask for anything new. */
export const TabOpen = createContext(true);
export const useTabOpen = (): boolean => use(TabOpen);
