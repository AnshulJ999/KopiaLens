import { useEffect, useRef } from "react";
import { hold } from "@/data/held";

/**
 * Panels and dialogs open over one another, often from different parts of the app. Only the one on
 * top answers to Escape and to a click outside it. While any is open, nothing behind it moves.
 */
const open: object[] = [];

/** `shown` is false as soon as it starts to close, so the next Escape already reaches what is under it. */
export function useLayer(shown: boolean): { isTop: () => boolean } {
  const self = useRef<object>({});
  useEffect(() => {
    if (!shown) return;
    const me = self.current;
    open.push(me);
    const letGo = hold();
    return () => {
      open.splice(open.indexOf(me), 1);
      letGo();
    };
  }, [shown]);
  return { isTop: () => open.at(-1) === self.current };
}

/** A notice floats above every dialog, and clicking it is not a click outside the dialog. */
export const isOnNotice = (event: Event): boolean => event.target instanceof Element && event.target.closest("[data-sonner-toaster]") !== null;
