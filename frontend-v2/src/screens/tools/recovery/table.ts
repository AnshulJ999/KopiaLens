import { FolderOpen, UploadSimple } from "@phosphor-icons/react";
import type { Action } from "@/actions/action";
import { showBackUpOf } from "@/panels/excluded/backUpOf";
import { openLocation } from "@/screens/excluded/data";
import { NOTHING, type TableSpec } from "@/ui/table/columns";
import { type Lost, openFolder, pathOn } from "../data";

export type Entry = Lost["items"][number];

/** A folder of a drive by where each part would come back from. `kopia`: a repository of it, if there is one. `id`: the drive's, when it is another computer's. `isHere`: something can still be backed up. */
export function lostTable({ repo, kopia, drive, id, folder, isHere }: { repo: string; kopia: string | null; drive: string; id: string; folder: string; isHere: boolean }): TableSpec<Entry> {
  const open = (next: string) => openFolder(repo, next);
  const wayOf = (e: Entry) => (folder ? `${folder}/${e.name}` : e.name);
  const go: Action<Entry> = { id: "open", icon: FolderOpen, label: () => ({ key: "tree:open" }), applies: ([e]) => !!e?.is_dir, run: ([e]) => { if (e) open(wayOf(e)); } };
  const show: Action<Entry> = { id: "show-in-excluded", icon: FolderOpen, label: () => ({ key: "excluded:unsaved.show" }), run: ([e]) => { if (e) openLocation(repo, pathOn(drive, e.is_dir ? wayOf(e) : folder), id); } };
  const backUp: Action<Entry> = { id: "back-up", icon: UploadSimple, label: () => ({ key: "tools:recovery.backUp" }), applies: ([e]) => isHere && kopia !== null && !!e && e.sums.nowhere[0] > 0, run: ([e]) => { if (e && kopia !== null) void showBackUpOf(kopia, pathOn(drive, folder), e.name); } };
  const size = (part: "all" | "kopia" | "backblaze" | "nowhere") => ({
    id: part, title: `tools:recovery.columns.${part}` as const, tip: `tools:recovery.tips.${part}` as const, min: 6.5, cell: { kind: "size" as const, value: (e: Entry) => (e.sums[part][0] ? e.sums[part][1] : NOTHING) },
  });
  const gone = size("nowhere");
  return {
    id: "recovery-folders", rowId: (e) => `${e.is_dir}/${e.name}`, sort: { column: "nowhere", descending: true }, select: "one", empty: "excluded:empty",
    open: (e) => { if (e.is_dir) open(wayOf(e)); }, actions: [go, show, backUp], copy: { path: (e) => pathOn(drive, wayOf(e)) },
    columns: [
      { id: "name", title: "excluded:columns.name", card: "title", grows: true, min: 14, max: 70, cell: { kind: "name", value: (e) => e.name, folder: (e) => e.is_dir } },
      { ...size("all"), card: "note" }, ...(kopia === null ? [] : [size("kopia")]), { ...size("backblaze"), ...(kopia === null && { title: "tools:recovery.fromBackblaze" as const }) }, { ...gone, card: "value", cell: { ...gone.cell, tone: (e) => (e.sums.nowhere[0] ? "danger" : undefined) } },
      { id: "files", title: "tools:recovery.columns.files", tip: "tools:recovery.tips.files", optional: true, cell: { kind: "count", value: (e) => e.sums.nowhere[0] || NOTHING } },
    ],
  };
}
