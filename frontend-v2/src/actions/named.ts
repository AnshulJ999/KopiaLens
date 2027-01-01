import type { Text, TextKey } from "@/text/text";
import type { Item } from "./holders";

/** One of them by its own name, several as "3 files", "2 folders" or "5 items". */
export const named = (one: TextKey, many: "details" | "restore" | "exclude" | "delete" | "excludeDelete") => (items: readonly Item[]): Text => {
  if (items.length < 2) return { key: one };
  const folders = items.filter((i) => i.folder).length;
  const what = folders === items.length ? "folder" : folders ? "item" : "file";
  return { key: `files:many.${many}.${what}` as TextKey, values: { count: items.length } };
};
export const single = (items: readonly Item[]): boolean => items.length === 1;
