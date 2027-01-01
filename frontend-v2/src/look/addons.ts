import type { Icon } from "@phosphor-icons/react";
import { create } from "zustand";

/** A button a developer add-on puts in the side bar of a phone, where there is no room for one that floats. */
export interface AddonButton { id: string; label: string; icon?: Icon; run: () => void }

export const useAddonButtons = create<{ buttons: readonly AddonButton[] }>()(() => ({ buttons: [] }));

/** Add-ons are plain scripts beside the page, so they tell it by an event. */
export function followAddons(): void {
  window.addEventListener("kl-addon-button", (e) => {
    const { detail } = e as CustomEvent<AddonButton>;
    useAddonButtons.setState(({ buttons }) => ({ buttons: [...buttons.filter((b) => b.id !== detail.id), detail] }));
  });
  // One that was there first waits for this.
  window.dispatchEvent(new Event("kl-addons-welcome"));
}
