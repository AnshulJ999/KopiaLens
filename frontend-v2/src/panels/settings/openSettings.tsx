import { create } from "zustand";
import { later } from "@/ui/later";
import { showPanel } from "@/ui/panel/open";
import type { SectionId } from "./fields";

const Settings = later(() => import("./Settings").then((m) => ({ default: m.Settings })));

/** The section that is open, kept for the next time. `null`: a phone's list of sections. */
export const useSettingsAt = create<{ at: SectionId | null; isOpen: boolean }>()(() => ({ at: null, isOpen: false }));

/** Opens Settings, at a section when one is named, else where it was left. */
export function openSettings(at?: SectionId): void {
  const { isOpen } = useSettingsAt.getState();
  useSettingsAt.setState({ isOpen: true, ...(at && { at }) });
  if (!isOpen) showPanel((close) => <Settings onClose={() => { useSettingsAt.setState({ isOpen: false }); close(); }} />);
}
