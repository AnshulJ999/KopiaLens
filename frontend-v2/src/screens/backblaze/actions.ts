import { Copy, FolderOpen, Info, MagnifyingGlass, Prohibit, TreeStructure } from "@phosphor-icons/react";
import type { Action } from "@/actions/action";
import { parentOf, type Volumes } from "@/data/backblaze";
import { showFile } from "@/panels/backblaze/FileDetails";
import { ruleForFile, ruleForFolder, ruleForName } from "@/panels/backblaze/GenerateRule";
import { copyText } from "@/ui/copy";
import { showInSearch, showInTree } from "./places";
import type { FoundFile } from "./queries";

/** A file or folder as Backblaze's lists name it. */
export interface Thing {
  path: string;
  name: string;
  folder: boolean;
}

const one = <T,>(run: (thing: T) => void) => ([thing]: readonly T[]) => { if (thing) run(thing); };
const isFolder = ([thing]: readonly Thing[]) => !!thing?.folder;

/** What can be done to a file or folder of Backblaze's. None of it changes anything there. */
export function thingActions(repo: string, v: Volumes) {
  return {
    ruleFolder: { id: "bz-rule-folder", icon: Prohibit, label: () => ({ key: "backblaze:actions.ruleFolder" }), applies: isFolder, run: one((x) => ruleForFolder(repo, v, x.path)) },
    ruleName: { id: "bz-rule-name", icon: Prohibit, label: () => ({ key: "backblaze:actions.ruleName" }), applies: (x) => isFolder(x) && x[0]?.name !== x[0]?.path, run: one((x) => ruleForName(repo, v, x.name)) },
    ruleFile: { id: "bz-rule-file", icon: Prohibit, label: () => ({ key: "backblaze:actions.ruleFile" }), applies: (x) => !isFolder(x), run: one((x) => ruleForFile(repo, x.name)) },
    inSearch: { id: "show-in-search", icon: MagnifyingGlass, label: () => ({ key: "backblaze:actions.showInSearch" }), run: one((x) => showInSearch(repo, x.name)) },
    copyPath: { id: "copy-path", icon: Copy, label: () => ({ key: "backblaze:actions.copyPath" }), run: one((x) => copyText(x.path)) },
  } satisfies Record<string, Action<Thing>>;
}

export const openAction = <Row,>(open: (row: Row) => void, applies: (row: Row) => boolean): Action<Row> => ({
  id: "open", icon: FolderOpen, label: () => ({ key: "backblaze:actions.open" }), applies: ([row]) => !!row && applies(row), run: one(open),
});

export const fileActions = (repo: string, v: Volumes): Action<FoundFile>[] => [
  { id: "details", icon: Info, label: () => ({ key: "backblaze:actions.details" }), run: one((f) => showFile(repo, v, f)) },
  { id: "browse-folder", icon: TreeStructure, label: () => ({ key: "backblaze:actions.browseFolder" }), run: one((f) => showInTree(repo, v, parentOf(v, f.full_path))) },
  { id: "bz-rule-file", icon: Prohibit, label: () => ({ key: "backblaze:actions.ruleFile" }), run: one((f) => ruleForFile(repo, f.name)) },
  { id: "copy-path", icon: Copy, label: () => ({ key: "backblaze:actions.copyPath" }), run: one((f) => copyText(f.full_path)) },
];
