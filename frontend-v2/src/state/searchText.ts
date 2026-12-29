import { useViews, viewKey } from "@/address/views";
import { changeView } from "@/address/view";

const DEFAULTS = { q: "", page: 1 };

/** A text to be found just as it is, whatever stands in it. */
export const exactly = (text: string): string => (/[\s"]|^-|^\w\w+:|^OR$/.test(text) ? `"${text.replaceAll('"', "*")}"` : text);

/** What is searched for in a repository: one text for the header's box and the Search tab's own. */
export function useSearchText(repo: string): [text: string, search: (text: string) => void] {
  const q = useViews((all) => all[viewKey(repo, "search")]?.q);
  return [q === undefined ? "" : String(q), (text) => changeView(repo, "search", DEFAULTS, { q: text, page: 1 })];
}
