import { ClockCounterClockwise, Prohibit, Scissors, Trash } from "@phosphor-icons/react";
import { api } from "@/api/client";
import { showExclude } from "@/panels/exclude/Exclude";
import { showPrune } from "@/panels/prune/Prune";
import { showDeleteFiles } from "@/panels/remove/DeleteFiles";
import { showDeleteFolder } from "@/panels/remove/DeleteFolder";
import type { Scope } from "@/panels/remove/useFolderDelete";
import { showRestore } from "@/panels/restore/Restore";
import { i18next } from "@/text/i18n";
import { notifyWarning } from "@/ui/notice";
import type { Action } from "./action";
import { type Item, sourceOf } from "./holders";
import { named, single } from "./named";

/** Restores what was picked. `version`: one version of a file, from its list. */
export function restoreItems(items: readonly Item[], version?: { snapshot_id: string; content_id?: string | null | undefined }): void {
  const [first] = items;
  if (!first) return;
  showRestore(first.repo, items.map(({ source, path, snapshot }) => ({
    source, full_path: path, ...(version ? { snapshot_id: version.snapshot_id, content_id: version.content_id ?? null, version: true } : snapshot && { snapshot_id: snapshot }),
  })));
}

/** Stops backing things up, and with "delete" also takes them out of the snapshots there are. */
export async function excludeItems(items: readonly Item[], mode: "exclude" | "delete" = "exclude"): Promise<void> {
  const [first] = items;
  if (!first) return;
  // A folder is looked for in every backup that covers it; one file is excluded where it was found.
  const source = items.length === 1 && !first.folder ? await sourceOf(first) : first.source;
  if (items.length === 1 && !first.folder && !source) return;
  showExclude(first.repo, items.map((i) => ({ path: i.path, folder: i.folder, source: i === first ? source : i.source })), mode);
}

/** The first backup that has each file which was listed without one. */
async function withSources(repo: string, files: readonly Item[]): Promise<{ source: string; full_path: string }[] | null> {
  const open = files.filter((f) => !f.source).map((f) => f.path);
  let held: Record<string, { source: string }[]> = {};
  if (open.length) {
    try {
      held = (await api.post("/api/tree/holders", { repo, full_paths: open })).paths;
    } catch {
      notifyWarning(i18next.t("files:holders.failed"));
      return null;
    }
  }
  return files.flatMap((f) => { const source = f.source ?? held[f.path]?.[0]?.source; return source ? [{ source, full_path: f.path }] : []; });
}

/** Deletes things from the backups: files by what they are, folders by where they are. `filters`: the ones of the screen they were picked on. */
export async function deleteItems(items: readonly Item[], filters?: Scope["filters"]): Promise<void> {
  const [first] = items;
  if (!first) return;
  const { repo } = first;
  if (items.some((i) => i.folder)) {
    return showDeleteFolder(repo, { ...(items.length === 1 ? { prefix: first.path, source: first.source } : { parts: items.map((i) => ({ source: i.source, prefix: i.path, folder: i.folder })) }), ...(filters && { filters }) });
  }
  const files = await withSources(repo, items);
  if (!files) return;
  if (files.length < items.length) notifyWarning(i18next.t("files:holders.leftOut", { count: items.length - files.length }));
  if (files.length) showDeleteFiles(repo, files);
}

/** Keeps some versions of a file, or some snapshots of a folder, and removes it from the rest. */
export async function pruneItem(item: Item): Promise<void> {
  const source = item.folder ? item.source : await sourceOf(item);
  if (item.folder || source) showPrune(item.repo, item.path, source, item.folder);
}

export const restore: Action<Item> = { id: "restore", icon: ClockCounterClockwise, label: named("files:restore", "restore"), short: { key: "files:restore" }, run: (items) => restoreItems(items) };
export const exclude: Action<Item> = { id: "exclude", icon: Prohibit, label: named("files:exclude", "exclude"), short: { key: "files:exclude" }, run: (items) => excludeItems(items) };
export const prune: Action<Item> = {
  id: "prune", icon: Scissors, feature: "prune", applies: single, label: ([item]) => ({ key: item?.folder ? "files:pruneSnapshots" : "files:pruneVersions" }), run: ([item]) => item && pruneItem(item),
};
export const remove: Action<Item> = {
  id: "delete", icon: Trash, danger: true, feature: "remove", label: (items) => named(items[0]?.folder ? "files:deleteFolder" : "files:deleteFile", "delete")(items), run: (items) => deleteItems(items),
};
export const excludeDelete: Action<Item> = { id: "exclude-delete", icon: Trash, danger: true, feature: "exclude_delete", label: named("files:excludeDelete", "excludeDelete"), run: (items) => excludeItems(items, "delete") };
