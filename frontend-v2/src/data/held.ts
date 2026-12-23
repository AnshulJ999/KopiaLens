import { create } from "zustand";
import { queryClient } from "./client";
import { reloadHeld } from "./stale";

/**
 * While rows are selected or a panel is open, new data waits instead of moving what the user is
 * working on. The header then offers to load it, and it loads by itself once nothing holds it.
 */
export const useHeld = create<{ holders: number; waiting: boolean }>()(() => ({ holders: 0, waiting: false }));

export const isHeld = (): boolean => useHeld.getState().holders > 0;
export const newDataWaits = (): void => useHeld.setState({ waiting: true });

export function loadWaiting(): void {
  useHeld.setState({ waiting: false });
  void reloadHeld(queryClient);
}

export function hold(): () => void {
  useHeld.setState((s) => ({ holders: s.holders + 1 }));
  return () => {
    useHeld.setState((s) => ({ holders: s.holders - 1 }));
    if (!isHeld() && useHeld.getState().waiting) loadWaiting();
  };
}
