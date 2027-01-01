import { allDrives, type DrivesState, type FolderChoice, type ListedDrive, type Setup } from "@/data/drives";

export type Options = DrivesState["options"];
export type Group = Options["groups"][number];

export interface DriveDraft {
  on: boolean;
  folders: readonly FolderChoice[];
}

/** What was changed on the page and isn't saved yet. What isn't in it stands as the server has it. */
export interface Changes {
  options: Partial<Options>;
  drives: Readonly<Record<string, DriveDraft>>;
  copy: { on: boolean; dir: string } | null;
}

export const UNCHANGED: Changes = { options: {}, drives: {}, copy: null };
export const isChanged = ({ options, drives, copy }: Changes): boolean => copy !== null || Object.keys(options).length + Object.keys(drives).length > 0;

export const driveOf = (changes: Changes, drive: ListedDrive): DriveDraft => changes.drives[drive.id] ?? { on: drive.on, folders: drive.folders };
export const optionsOf = (state: DrivesState, changes: Changes): Options => ({ ...state.options, ...changes.options });
/** The first time, a copy is suggested where there is another disk for it. */
export const copyOf = ({ copy: { dir, suggested }, set_up: isSetUp }: DrivesState, changes: Changes) =>
  changes.copy ?? { on: dir !== "" || (!isSetUp && suggested !== null), dir: dir || (suggested ?? "") };

export const setupOf = (state: DrivesState, changes: Changes): Setup => ({
  ...optionsOf(state, changes),
  drives: allDrives(state).map((drive) => {
    const { on, folders } = driveOf(changes, drive);
    return { id: drive.id, on, folders: [...folders] };
  }),
});

/** Folders and groups whose earlier files go once this is saved. Only lists that have earlier files can lose any. */
export function losing(state: DrivesState, changes: Changes): { groups: Group[]; folders: string[] } {
  const listed = allDrives(state).filter((d) => (d.list?.snapshots ?? 0) > 1 && driveOf(changes, d).on);
  if (!listed.length) return { groups: [], folders: [] };
  const keepsAll = (all: readonly FolderChoice[], path: string) => (all.find((f) => f.path === path)?.keep ?? "full") === "full";
  return {
    groups: optionsOf(state, changes).groups.filter((g) => !state.options.groups.includes(g)),
    folders: listed.flatMap((d) => driveOf(changes, d).folders.filter((f) => f.keep !== "full" && keepsAll(d.folders, f.path)).map((f) => f.path)),
  };
}
