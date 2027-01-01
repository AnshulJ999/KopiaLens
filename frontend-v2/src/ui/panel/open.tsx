import type { ReactNode } from "react";
import { create } from "zustand";
import { SafePanel } from "./SafePanel";

interface Open {
  key: number;
  draw: (close: () => void) => ReactNode;
  /** Told when it is gone, whichever way: closed by itself, or taken away with the others. */
  gone: (() => void) | undefined;
}

const usePanels = create<{ open: readonly Open[] }>()(() => ({ open: [] }));
let last = 0;

/**
 * Opens a panel over whatever is there: `showPanel((close) => <NewSnapshot repo={repo} onClose={close} />)`.
 * For the panels an address should lead back to, use the address instead (design, "Addresses").
 */
export function showPanel(draw: Open["draw"], gone?: () => void): void {
  const key = ++last;
  usePanels.setState(({ open }) => ({ open: [...open, { key, draw, gone }] }));
}

function takeAway(which: (panel: Open) => boolean): void {
  const { open } = usePanels.getState();
  const leaving = open.filter(which);
  usePanels.setState({ open: open.filter((p) => !leaving.includes(p)) });
  for (const { gone } of leaving) gone?.();
}

/** Takes every one of them away at once, for going somewhere else. */
export const closePanels = (): void => takeAway(() => true);

export function PanelHost() {
  const open = usePanels((s) => s.open);
  return open.map(({ key, draw }) => {
    const close = () => takeAway((p) => p.key === key);
    return <SafePanel key={key} onClose={close}>{draw(close)}</SafePanel>;
  });
}
