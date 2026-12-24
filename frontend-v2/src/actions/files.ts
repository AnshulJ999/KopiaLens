import { ClockCounterClockwise, Copy, DownloadSimple, HardDrive, Info, MagnifyingGlass, TreeStructure } from "@phosphor-icons/react";
import { openThing } from "@/address/panel";
import { openTab } from "@/address/view";
import { viewNow } from "@/address/views";
import { folderOf } from "@/data/owners";
import { nameOf, parentOf } from "@/format/paths";
import { savePrefs } from "@/state/prefs";
import { showSelection } from "@/panels/selection/Selection";
import { copyText } from "@/ui/copy";
import { notifyFailure } from "@/ui/notice";
import type { Action } from "./action";
import { downloadItem, mountItem, mountLabel } from "./fetchFile";
import { type Item, sourceOf } from "./holders";
import { named, single } from "./named";

const one = (run: (item: Item) => void | Promise<void>) => ([item]: readonly Item[]) => item && run(item);

/** Opens the panel of a file or folder. */
export async function openDetails(item: Item): Promise<void> {
  if (item.folder) return openThing({ kind: "folder", path: item.path, source: item.source });
  const source = await sourceOf(item);
  if (source) openThing({ kind: "file", path: item.path, source });
}

/** Lists a folder's files in Search, or finds files of the same name. Its filters stay for a folder; the page and the kind of list were those of another one. */
export function showInSearch({ repo, path, folder }: Item): void {
  const { sort: _sort, page: _page, view: _view, ...view } = viewNow(repo, "search");
  if (folder) savePrefs({ search_kind: "files" }).catch(notifyFailure);
  openTab(repo, "search", { ...(folder ? view : {}), q: folder ? path : nameOf(path) });
}

export const details: Action<Item> = {
  id: "details", icon: Info, label: named("files:details", "details"), short: { key: "files:details" }, run: (items) => (single(items) ? items[0] && openDetails(items[0]) : showSelection(items)),
};
export const inSearch: Action<Item> = { id: "show-in-search", icon: MagnifyingGlass, label: () => ({ key: "files:showInSearch" }), applies: single, run: one(showInSearch) };
export const itsFiles: Action<Item> = { ...inSearch, id: "show-files", label: () => ({ key: "files:showFiles" }), applies: (items) => single(items) && !!items[0]?.folder };
export const inTree: Action<Item> = {
  id: "show-in-tree", icon: TreeStructure, label: () => ({ key: "files:showInTree" }), applies: (items) => single(items) && !!items[0]?.source,
  run: one(({ repo, path, source }) => { if (source) openTab(repo, "tree", { source, mode: "all", folder: parentOf(path) ?? folderOf(source) }); }),
};
export const inSnapshots: Action<Item> = {
  id: "show-in-snapshots", icon: ClockCounterClockwise, label: () => ({ key: "files:showInSnapshots" }), applies: (items) => single(items) && !!items[0]?.source,
  run: one(({ repo, source }) => { if (source) openTab(repo, "snapshots", { source }); }),
};
export const download: Action<Item> = { id: "download", icon: DownloadSimple, label: () => ({ key: "files:download.name" }), applies: single, run: one((item) => downloadItem(item)) };
export const mount: Action<Item> = { id: "mount", icon: HardDrive, label: ([item]) => ({ key: item?.snapshot || item?.folder ? "files:mount.as" : "files:mount.latest", values: { label: mountLabel() } }), applies: single, run: one(mountItem) };
export const copyPath: Action<Item> = {
  id: "copy-path", icon: Copy, label: (items) => (items.length < 2 ? { key: "files:copyPath" } : { key: "files:copyPaths", values: { count: items.length } }),
  run: (items) => copyText(items.map((i) => i.path).join("\n")),
};
export const copySource: Action<Item> = {
  id: "copy-source", icon: Copy, label: () => ({ key: "files:copySource" }), applies: (items) => single(items) && !!items[0]?.source, run: one(({ source }) => copyText(source ?? "")),
};
