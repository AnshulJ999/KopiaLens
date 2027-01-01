import { changeView, openTab } from "@/address/view";
import { driveOf, type Volumes } from "@/data/backblaze";
import { exactly } from "@/state/searchText";

/** What the tabs' addresses can say. An empty drive in Tree is the one that was open last. */
export const SEARCH = { q: "", page: 1, drive: "", status: "all", ext: "", hide: "", folders: false, sort: "size", down: true, size: "500" };
export type SearchView = typeof SEARCH;

export const TREE = { drive: "", folder: "" };
export const EVERY_DRIVE = "*ALL*";

/** The days of a drive and the page that sets up its list are those of kopia's Excluded tab, with the same words in the address. */
export const EXCLUDED = { folder: "", show: "all", page: "", day: 0 };

/** Goes into a folder of the open tab; the browser's Back returns from it. */
export const openInTree = (repo: string, folder: string): void => changeView(repo, "tree", TREE, { folder }, true);
export const openInExcluded = (repo: string, folder: string): void => changeView(repo, "excluded", EXCLUDED, { folder, page: "", day: 0 }, true);
/** Lists the files of a folder that was found. */
export const listFolder = (repo: string, folder: string): void => changeView(repo, "search", SEARCH, { q: exactly(folder), folders: false, page: 1 });

export const showInTree = (repo: string, v: Volumes, folder: string): void => openTab(repo, "tree", { drive: driveOf(v, folder) ?? "", folder });
/** Opens Search with only these filters on. */
export const showInSearch = (repo: string, q: string, filters: Partial<SearchView> = {}): void => openTab(repo, "search", { ...filters, ...(q && { q: exactly(q) }) });
export const showChurn = (repo: string): void => openTab(repo, "churn");
