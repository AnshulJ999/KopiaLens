import type { ReactNode } from "react";

/**
 * The frame every panel and dialog shares: header, close button, scrolling body, footer. What goes
 * inside is each panel's own business, since they do different jobs.
 *
 * Three widths, in rem: a question, a form, and a panel with figures and lists. On a phone every
 * size fills the screen and the footer stays at the bottom.
 */
export const PANEL_WIDTH = { small: 28, medium: 40, large: 54 } as const;
export type PanelSize = keyof typeof PANEL_WIDTH;

export interface PanelProps {
  /** Its name in test ids and in the address. */
  id: string;
  size: PanelSize;
  title: ReactNode;
  /** One line under the title: the path, the source, the date. */
  subtitle?: ReactNode;
  /** Opened from another panel: goes back to it, where closing would lose the place. */
  onBack?: () => void;
  onClose: () => void;
  /**
   * Asked before closing by the button, Escape or a click outside. Resolve false to stay open; this
   * is where unsaved changes are offered to be saved, kept or discarded.
   */
  mayClose?: () => boolean | Promise<boolean>;
  /** Buttons beside the title: what can be done while something runs. */
  tools?: ReactNode;
  /** Off when `tools` has a clearer way to leave. Escape and a click outside still work. */
  closeButton?: boolean;
  children: ReactNode;
  /** Buttons that act on the thing itself sit at the start, the panel's own at the end. */
  footer?: { start?: ReactNode; end: ReactNode };
}
