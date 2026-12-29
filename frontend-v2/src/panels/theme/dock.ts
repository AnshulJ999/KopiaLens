import { create } from "zustand";
import { closePanels } from "@/ui/panel/open";

export const useThemeDock = create<{ isOpen: boolean }>()(() => ({ isOpen: false }));

/** Opens what changes the theme, beside the page. Settings gives way, since it would cover what changes. */
export function customizeTheme(): void {
  closePanels();
  useThemeDock.setState({ isOpen: true });
}
export const closeThemeDock = (): void => useThemeDock.setState({ isOpen: false });
