import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { openTab } from "@/address/view";
import { viewNow } from "@/address/views";
import { repoKey } from "@/data/areas";
import { queryClient } from "@/data/client";
import { isOneWay, nameOf, separatorOf, trail, withoutEnd } from "@/format/paths";
import { notifyFailure } from "@/ui/notice";

export type Drives = Answer<"/api/excluded/drives", "get">;
export type Drive = Drives["drives"][number];
export type Listing = Answer<"/api/excluded/list", "get">;
export type Entry = Listing["items"][number];
export type Scan = Listing["scans"][number];
export type DiskLookup = Drives["disk_lookup"];
export type BackedUpAs = NonNullable<Drive["backed_up_as"]>;

/** What the tab's address can say. No folder: the drives, and the places added in Settings. */
export const EXCLUDED = {
  folder: "", show: "", /** The drive of another computer the folder is on. */ drive: "", /** "setup": which drives have a list. */ page: "",
  /** The number of an earlier day to show, and of the one it is compared with. 0: now. */ day: 0, to: 0, /** "changed": only what is different. */ only: "",
};
export const SHOWN = ["excluded", "backed", "all"] as const;
export type Shown = (typeof SHOWN)[number];

/** `isEarlier`: stays on the day that is open. */
export const openLocation = (repo: string, folder: string, drive = "", isEarlier = false): void => {
  const { folder: _folder, drive: _drive, page: _page, day, to, only, ...view } = viewNow(repo, "excluded");
  openTab(repo, "excluded", { ...view, ...(folder && { folder }), ...(folder && drive && { drive }), ...(isEarlier && { ...(day && { day }), ...(to && { to }), ...(only && { only }) }) });
};

// While something is counted, the figures come in one by one. Asking again only reads what is there.
const AGAIN = 3000;

export const drivesQuery = (repo: string) => queryOptions({
  queryKey: repoKey("excluded", repo, "drives"),
  queryFn: ({ signal }) => api.get("/api/excluded/drives", { signal }),
  refetchInterval: ({ state: { data } }) => (data && (data.drives.some((d) => d.counting) || data.disk_lookup.scans.length) ? AGAIN : false),
});
export const listQuery = (repo: string, folder: string, drive: string) => queryOptions({
  queryKey: repoKey("excluded", repo, "list", folder, drive),
  queryFn: ({ signal }) => api.get("/api/excluded/list", { query: { path: folder, ...(drive && { drive }) }, signal }),
  // The folder before stays, dimmed, until the next one is there. One from another drive would pass for this one.
  placeholderData: (before, last) => (last?.queryKey[4] === drive && isOneWay(String(last.queryKey[3]), folder) ? before : undefined),
  refetchInterval: ({ state: { data } }) => (data && (data.counting || data.scans.length) ? AGAIN : false),
});
/** What keeps parts of a folder out of the backups, and where each rule stands. */
export const reasonsQuery = (repo: string, path: string, drive: string) => queryOptions({
  queryKey: repoKey("excluded", repo, "reasons", path, drive),
  queryFn: ({ signal }) => api.get("/api/excluded/reasons", { query: { path, ...(drive && { drive }) }, signal }),
});
export type Reasons = Answer<"/api/excluded/reasons", "get">;

/** The backups that hold a folder or file, and the rule that leaves it out of each. */
export const whyQuery = (repo: string, { path, folder, drive }: { path: string; folder: boolean; drive: string }) => queryOptions({
  queryKey: repoKey("excluded", repo, "why", drive, path),
  queryFn: ({ signal }) => api.get("/api/excluded/why", { query: { path, is_folder: folder, ...(drive && { drive }) }, signal }),
});

const reload = (repo: string) => queryClient.invalidateQueries({ queryKey: repoKey("excluded", repo) });

export const countSize = (repo: string, path: string): Promise<void> => api.post("/api/disk-lookup/count", { path }).then(() => reload(repo), notifyFailure);
export const stopCounting = (repo: string, id: number): Promise<void> => api.post("/api/disk-lookup/stop", { id }).then(() => reload(repo), notifyFailure);
/** Counts the tab started by itself stop once it is left; one that was asked for goes on. */
export const leaveScans = (): void => void api.post("/api/disk-lookup/left", {}).catch(() => { /* they end by themselves */ });

/** A folder of its own on this computer: "C:" alone would be the open folder of that drive. */
const whole = (path: string): string => (/^[A-Za-z]:$/.test(path) ? `${path}\\` : path);

/** The drive or added place a folder is in, the longest that fits, so that the way to it starts there. */
function rootOf(drives: readonly Drive[], folder: string): Drive | undefined {
  const same = (path: string) => (separatorOf(path) === "\\" ? withoutEnd(path).toLowerCase() : withoutEnd(path));
  const inside = (d: Drive) => {
    const [root, separator] = [same(d.path), separatorOf(d.path)];
    return same(folder) === root || same(folder).startsWith(root.endsWith(separator) ? root : root + separator);
  };
  return drives.filter(inside).toSorted((a, b) => withoutEnd(b.path).length - withoutEnd(a.path).length)[0];
}

/** From the drive or place down to a folder. `drive`: the one of another computer it is on. */
export function crumbsOf(drives: readonly Drive[], folder: string, drive: string): { id: string; label: string }[] {
  if (!folder) return [];
  const root = rootOf(drives.filter((d) => (drive ? d.drive === drive : !d.computer)), folder);
  const steps = trail(withoutEnd(folder), root?.path ?? "").map((path) => ({ id: whole(path), label: nameOf(path) || path }));
  return root ? [{ id: root.path, label: [...(root.computer ? [root.computer.name] : []), withoutEnd(root.path)].join(" ") }, ...steps] : steps;
}
