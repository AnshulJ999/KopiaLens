import { create } from "zustand";

/** The page of the documentation that is open: a file of docs/ without its ending, and a heading in it. */
export interface OpenPage {
  page: string;
  section: string;
}
export const CONTENTS = "README";
export const useOpenDocs = create<{ open: OpenPage | null }>()(() => ({ open: null }));

/** Opens the documentation, over whatever is there. */
export const showDocs = (page: string = CONTENTS, section = ""): void => useOpenDocs.setState({ open: { page, section } });
export const closeDocs = (): void => useOpenDocs.setState({ open: null });
