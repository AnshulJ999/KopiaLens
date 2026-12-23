import { useSyncExternalStore } from "react";

/**
 * Two layouts from one set of screens. The phone layout is for narrow windows and for phones held
 * sideways; everything else, tablets included, gets the desktop layout. index.css has the same
 * condition as the `phone:` variant: change both.
 *
 * Touch is a separate question (`touch:` in classes): a tablet needs larger hit areas and a visible
 * "…" on rows, a narrow window on a computer doesn't.
 */
const PHONE = "(width < 40rem), ((pointer: coarse) and (height < 30rem))";
const phone = window.matchMedia(PHONE);
const touch = window.matchMedia("(pointer: coarse)");

const follow = (query: MediaQueryList) => (changed: () => void) => {
  query.addEventListener("change", changed);
  return () => query.removeEventListener("change", changed);
};
const followPhone = follow(phone);
const followTouch = follow(touch);

export const useIsPhone = (): boolean => useSyncExternalStore(followPhone, () => phone.matches);
export const useIsTouch = (): boolean => useSyncExternalStore(followTouch, () => touch.matches);
