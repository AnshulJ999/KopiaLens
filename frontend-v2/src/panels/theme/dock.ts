import { create } from "zustand";
import { dropTried } from "@/look/appearance";
import { closePanels } from "@/ui/panel/open";

export const useThemeDock = create<{ isOpen: boolean }>()(() => ({ isOpen: false }));

/** Opens what changes the theme, beside the page. Settings gives way, since it would cover what changes. */
export function customizeTheme(): void {
  closePanels();
  useThemeDock.setState({ isOpen: true });
}
export function closeThemeDock(): void {
  dropTried();
  useThemeDock.setState({ isOpen: false });
}
