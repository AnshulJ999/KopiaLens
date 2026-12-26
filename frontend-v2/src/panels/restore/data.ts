import { keepPreviousData, queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { appKey, repoKey } from "@/data/areas";
import { toDate } from "@/format/format";
import { folderOf } from "@/data/owners";

export type RestorePlan = Answer<"/api/restore/plan", "post">;
export type Holder = Answer<"/api/tree/holders", "post">["paths"][string][number];
export type Target = "folder" | "original" | "beside";

export interface RestoreItem {
  source: string | null;
  full_path: string;
  /** Looked at in this snapshot; the newest one that has it when left out. */
  snapshot_id?: string | null;
  /** One version of a file: its content, or the one `snapshot_id` holds. */
  content_id?: string | null;
  version?: boolean;
}

/** kopia's own options, by the names the restore job takes. */
export interface Options {
  restore_owners: boolean; restore_permissions: boolean; restore_times: boolean; skip_existing: boolean; ignore_errors: boolean; write_files_atomically: boolean;
  write_sparse_files: boolean; ignore_permission_errors: boolean; overwrite_files: boolean; overwrite_directories: boolean; overwrite_symlinks: boolean; delete_extra: boolean;
  zip_uncompressed: boolean; parallel: number; shallow: string; shallow_minsize_kb: string;
}

// With `overwrite_directories` off, kopia restores nothing into a folder that exists already.
export const PRESETS = {
  safe: { skip_existing: true, overwrite_files: false, overwrite_directories: true, overwrite_symlinks: false, delete_extra: false },
  replace: { skip_existing: false, overwrite_files: true, overwrite_directories: true, overwrite_symlinks: true, delete_extra: false },
  exact: { skip_existing: false, overwrite_files: true, overwrite_directories: true, overwrite_symlinks: true, delete_extra: true },
} as const satisfies Record<string, Partial<Options>>;
export type Preset = keyof typeof PRESETS | "custom";

export const OPTIONS: Options = {
  restore_owners: true, restore_permissions: true, restore_times: true, ignore_errors: true, write_files_atomically: false, write_sparse_files: false, ignore_permission_errors: true,
  parallel: 8, shallow: "", shallow_minsize_kb: "", zip_uncompressed: false, ...PRESETS.safe,
};
export const presetOf = (options: Options): Preset =>
  (Object.keys(PRESETS) as (keyof typeof PRESETS)[]).find((name) => Object.entries(PRESETS[name]).every(([option, on]) => options[option as keyof Options] === on)) ?? "custom";

/** What the server is asked. */
export interface Ask { repo: string; items: readonly (RestoreItem & { source: string })[]; target_mode: Target; target: string; options: Options }

/** What a comparison is about. The options that only say how files are written, such as their owners, don't make it another one. */
export const comparedOf = ({ items, target_mode, target, options }: Ask) => ({
  items, target_mode, target, existing: (Object.keys(PRESETS.safe) as (keyof typeof PRESETS.safe)[]).map((name) => options[name]),
});
/** Long enough for the window to show what its button has just asked for. */
const JUST_ASKED = 5_000;

/** `preview`: also compares with what is at the destination, which is slower. */
export const planQuery = (ask: Ask, preview: boolean) => queryOptions({
  queryKey: repoKey("snapshots", ask.repo, "restore", comparedOf(ask), preview),
  queryFn: async ({ signal }) => {
    // Without a destination yet, only what the items are.
    const nowhere = ask.target_mode === "folder" && !ask.target;
    const plan = await api.post("/api/restore/plan", { ...ask, items: [...ask.items], options: { ...ask.options }, target: nowhere ? "_" : ask.target, preview }, { signal });
    return nowhere ? { ...plan, items: plan.items.map((i) => ({ ...i, target: "" })) } : plan;
  },
  staleTime: JUST_ASKED,
  placeholderData: keepPreviousData,
});

/** Every path of a list the preview shows the start of. */
export const wholePlan = (ask: Ask) => api.post("/api/restore/plan", { ...ask, items: [...ask.items], options: { ...ask.options }, preview: true, paths_shown: 1_000_000 });

export const startCheck = async (ask: Ask) => (await api.post("/api/restore/check", { ...ask, items: [...ask.items], options: { ...ask.options }, preview: true })).check_id;
export const stopCheck = (id: string) => api.post("/api/restore/check/{check_id}/stop", undefined, { path: { check_id: id } }).catch(() => { /* it may have finished by itself */ });
export const checkQuery = (id: string) => queryOptions({
  queryKey: appKey("restore-check", id),
  queryFn: ({ signal }) => api.get("/api/restore/check/{check_id}", { path: { check_id: id }, signal }),
  enabled: id !== "",
  staleTime: 0,
  refetchInterval: ({ state }) => (state.data && state.data.state !== "running" ? false : 1000),
});

const minute = (h: Holder) => (h.latest ? Math.floor(toDate(h.latest).getTime() / 60_000) : 0);
/** The backups that have each path, the one with the newest snapshot first. The same minute is the same run: then the closest folder. */
export const holdersQuery = (repo: string, paths: readonly string[]) => queryOptions({
  queryKey: repoKey("snapshots", repo, "holders", paths),
  queryFn: async ({ signal }) => {
    const found = await api.post("/api/tree/holders", { repo, full_paths: [...paths], detail: paths.length <= 25, folders: true }, { signal });
    const best = (a: Holder, b: Holder) => minute(b) - minute(a) || folderOf(b.source).length - folderOf(a.source).length;
    return Object.fromEntries(paths.map((path) => [path, (found.paths[path] ?? []).toSorted(best)]));
  },
  enabled: paths.length > 0,
});
