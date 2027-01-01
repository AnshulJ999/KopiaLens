import { useEffect, useRef } from "react";
import { hold } from "@/data/held";

/**
 * Panels and dialogs open over one another, often from different parts of the app. Only the one on
 * top answers to Escape and to a click outside it. While any is open, nothing behind it moves.
 */
const open: object[] = [];

/**
 * `shown` is false as soon as it starts to close, so the next Escape already reaches what is under it.
 * `still` is off for what stands beside the app: that goes on as if it weren't there.
 */
export function useLayer(shown: boolean, { still = true }: { still?: boolean } = {}): { isTop: () => boolean } {
  const self = useRef<object>({});
  useEffect(() => {
    if (!shown) return;
    const me = self.current;
    open.push(me);
    const letGo = still ? hold() : undefined;
    return () => {
      open.splice(open.indexOf(me), 1);
      letGo?.();
    };
  }, [shown, still]);
  return { isTop: () => open.at(-1) === self.current };
}

/** A notice floats above every dialog, and clicking it is not a click outside the dialog. */
export const isOnNotice = (event: Event): boolean => event.target instanceof Element && event.target.closest("[data-sonner-toaster]") !== null;
