import { create } from "zustand";

/** What is typed in the header's search box, which the Search tab searches for. */
export const useSearchText = create<{ text: string; setText: (text: string) => void }>()((set) => ({
  text: "",
  setText: (text) => set({ text }),
}));
