import type { ReactNode } from "react";
import { create } from "zustand";
import { SafePanel } from "./SafePanel";

interface Open {
  key: number;
  draw: (close: () => void) => ReactNode;
}

const usePanels = create<{ open: readonly Open[] }>()(() => ({ open: [] }));
let last = 0;

/**
 * Opens a panel over whatever is there: `showPanel((close) => <NewSnapshot repo={repo} onClose={close} />)`.
 * For the panels an address should lead back to, use the address instead (design, "Addresses").
 */
export function showPanel(draw: Open["draw"]): void {
  const key = ++last;
  usePanels.setState(({ open }) => ({ open: [...open, { key, draw }] }));
}

/** Takes every one of them away at once, for going somewhere else. */
export const closePanels = (): void => usePanels.setState({ open: [] });

export function PanelHost() {
  const open = usePanels((s) => s.open);
  return open.map(({ key, draw }) => {
    const close = () => usePanels.setState((s) => ({ open: s.open.filter((p) => p.key !== key) }));
    return <SafePanel key={key} onClose={close}>{draw(close)}</SafePanel>;
  });
}
