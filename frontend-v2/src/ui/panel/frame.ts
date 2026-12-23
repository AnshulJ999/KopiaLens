import type { ReactNode } from "react";

/**
 * The frame every panel and dialog shares: header, close button, scrolling body, footer. What goes
 * inside is each panel's own business, since they do different jobs.
 *
 * Six widths, in rem: a few choices, a question with its facts, a form, a panel with figures and
 * lists, a file's or folder's own panel, and pages to read with a list beside them. On a phone every
 * size fills the screen and the footer stays at the bottom.
 */
export const PANEL_WIDTH = { small: 28, question: 34, medium: 40, large: 54, wide: 62, page: 72 } as const;
export type PanelSize = keyof typeof PANEL_WIDTH;

export interface PanelProps {
  /** Its name in test ids and in the address. */
  id: string;
  size: PanelSize;
  /** As high as there is room for, whatever is in it: nothing jumps when its content changes. */
  tall?: boolean;
  title: ReactNode;
  /** Above the title: the way back through the panels it was opened from. */
  above?: ReactNode;
  /** Behind a "?" beside the title: what this panel does. */
  help?: ReactNode;
  /** The page of the documentation about it: "delete-files", or a part of one, "delete-files#delete-a-folder". */
  docs?: string;
  /** In the title's own row, after it: a search over what the panel holds, a way into the documentation. */
  beside?: ReactNode;
  /** One line under the title: the path, the source, the date. */
  subtitle?: ReactNode;
  /** Opened from another panel: goes back to it, where closing would lose the place. */
  onBack?: () => void;
  onClose: () => void;
  /**
   * Asked before closing by the button, Escape or a click outside. Resolve false to stay open; this
   * is where unsaved changes are offered to be saved, kept or discarded. `aside`: it was Escape or a
   * click outside, which can happen by accident.
   */
  mayClose?: (aside: boolean) => boolean | Promise<boolean>;
  /** Buttons beside the title: what can be done while something runs. */
  tools?: ReactNode;
  /** Off when `tools` has a clearer way to leave. Escape and a click outside still work. */
  closeButton?: boolean;
  /** Between the header and the body, and always in view: figures, tabs. */
  top?: ReactNode;
  /** What the body shows, where that changes: another place starts at its top, one seen before where it was left. */
  place?: string;
  children: ReactNode;
  /** Buttons that act on the thing itself sit at the start, the panel's own at the end. A `bar` takes the whole row. */
  footer?: { start?: ReactNode; end: ReactNode } | { bar: ReactNode };
}
