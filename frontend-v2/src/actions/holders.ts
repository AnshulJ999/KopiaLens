import { api } from "@/api/client";
import { folderOf } from "@/data/owners";
import { i18next } from "@/text/i18n";
import { notifyInfo, notifyWarning } from "@/ui/notice";

/** A backed-up file or folder something can be done to. */
export interface Item {
  repo: string;
  path: string;
  folder: boolean;
  /** The backup it is in; null where a list merges several, and it is looked up when it matters. */
  source: string | null;
  /** The snapshot it is looked at in; none means the newest one that has it. */
  snapshot?: string | null;
  /** Its figures, where the row it was picked from had them. */
  size?: number | null;
  physical?: number | null;
}

/** The backup to act on. In a merged list the first one that holds it, and the user is told when there are more. */
export async function sourceOf({ repo, path, source, folder }: Item): Promise<string | null> {
  if (source) return source;
  let holders: string[];
  try {
    const { paths } = await api.post("/api/tree/holders", { repo, full_paths: [path], folders: folder });
    holders = (paths[path] ?? []).map((h) => h.source);
  } catch {
    notifyWarning(i18next.t("files:holders.failed"));
    return null;
  }
  const [first] = holders;
  if (!first) {
    notifyWarning(i18next.t("files:holders.none"));
    return null;
  }
  if (holders.length > 1) notifyInfo(i18next.t("files:holders.several", { count: holders.length, source: folderOf(first) }));
  return first;
}
