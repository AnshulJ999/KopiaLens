import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer, Body } from "@/api/schema";
import { changeView, openTab } from "@/address/view";
import { appKey, repoKey } from "@/data/areas";
import { queryClient } from "@/data/client";
import { drivesStateQuery, type ListedDrive } from "@/data/drives";
import { separatorOf, withoutEnd } from "@/format/paths";
import { onDrive } from "@/screens/excluded/days";
import { notifyFailure } from "@/ui/notice";

/** What the tab's address can say. No tool: the page they all start from. */
export const TOOLS = {
  tool: "", /** The drive a tool is about, by its id, and a folder of it as names with "/" between them. */ drive: "", folder: "",
  /** The number of the drive's list to go by. 0: the newest. */ day: 0, /** A recovery that was started. */ plan: "",
};
export type ToolsView = typeof TOOLS;
export type Tool = "recovery" | "check" | "backblaze";
export const openTool = (repo: string, tool: Tool, view: Partial<ToolsView> = {}): void => openTab(repo, "tools", { tool, ...view });

/** "What if this drive fails?", from a list of drives. `drive`: its id, when it is another computer's. */
export async function openRecovery(repo: string, path: string, drive: string): Promise<void> {
  try {
    const on = onDrive(await queryClient.ensureQueryData(drivesStateQuery), path, drive);
    openTool(repo, "recovery", on ? { drive: on.id } : {});
  } catch (error) {
    notifyFailure(error);
  }
}

/** Goes into a folder of the drive that is open. */
export const openFolder = (repo: string, folder: string): void => changeView(repo, "tools", TOOLS, { folder }, true);

export type Lost = Answer<"/api/drives/lost", "get">;
export type Preview = Answer<"/api/recoveries/plan", "get">;
export type Recovery = Answer<"/api/recoveries", "get">["plans"][number];
export type Checked = NonNullable<Answer<"/api/drives/check", "get">["result"]>;

/** What would come back of each drive. The server makes newer figures behind the answer. */
export const lostSumsQuery = queryOptions({
  queryKey: ["excluded", "", "lost-sums"] as const,
  queryFn: ({ signal }) => api.get("/api/drives/lost/sums", { signal }),
  refetchInterval: ({ state: { data } }) => (data?.refreshing ? 3000 : false),
});

export interface Part { drive: string; day: number; folder: string }
const asked = ({ drive, day, folder }: Part) => ({ drive, ...(day && { snapshot: day }), ...(folder && { path: folder }) });

export const lostQuery = (repo: string, part: Part) => queryOptions({
  queryKey: repoKey("excluded", repo, "lost", part.drive, part.day, part.folder),
  queryFn: ({ signal }) => api.get("/api/drives/lost", { query: asked(part), signal }),
  placeholderData: (before, last) => (last?.queryKey[3] === part.drive && last.queryKey[4] === part.day ? before : undefined),
});
export const previewQuery = (repo: string, part: Part) => queryOptions({
  queryKey: repoKey("excluded", repo, "recovery", part.drive, part.day, part.folder),
  queryFn: ({ signal }) => api.get("/api/recoveries/plan", { query: asked(part), signal }),
});
export const lostFilesQuery = (repo: string, part: Part, what: "nowhere" | "backblaze") => queryOptions({
  queryKey: repoKey("excluded", repo, "lost-files", part.drive, part.day, part.folder, what),
  queryFn: ({ signal }) => api.get("/api/drives/lost/files", { query: { ...asked(part), what }, signal }),
});
export const besideQuery = (repo: string, path: string) => queryOptions({
  queryKey: repoKey("excluded", repo, "beside-backblaze", path),
  queryFn: ({ signal }) => api.get("/api/drives/beside-backblaze", { query: { path }, signal }),
  placeholderData: (before) => before,
});

/** The room a whole recovery takes. */
export const needsOf = ({ sums, brings }: Preview): number => Math.max(brings[1], sums.kopia[1]) + sums.backblaze[1];

const BUSY = 1500;
export const isBusy = (r: Recovery): boolean => r.state === "running" || r.check !== null;
export const recoveriesQuery = queryOptions({
  queryKey: appKey("recoveries"),
  queryFn: async ({ signal }) => (await api.get("/api/recoveries", { signal })).plans,
  refetchInterval: ({ state: { data } }) => (data?.some(isBusy) ? BUSY : false),
});

function keep(plan: Recovery): Recovery {
  queryClient.setQueryData(recoveriesQuery.queryKey, (all) => [plan, ...(all ?? []).filter((p) => p.id !== plan.id)].toSorted((a, b) => b.made - a.made));
  return plan;
}
export const startRecovery = (body: Body<"/api/recoveries/start", "post">): Promise<Recovery> => api.post("/api/recoveries/start", body).then(keep);
type Step = Body<"/api/recoveries/{plan}", "post">["do"];
/** One step of a recovery. It says how things stand afterwards. */
export async function step(plan: string, what: Step, target?: string): Promise<void> {
  const answer = await api.post("/api/recoveries/{plan}", { do: what, ...(target && { target }) }, { path: { plan } });
  if ("forgotten" in answer) queryClient.setQueryData(recoveriesQuery.queryKey, (all) => all?.filter((p) => p.id !== plan));
  else keep(answer);
}

/** How far the restores are, from 0 to 100, by the bytes that are through. */
export const percentOf = ({ restored, to_restore: all, done, pieces }: Recovery): number => Math.floor(all[1] ? restored[1] / all[1] * 100 : pieces ? done / pieces * 100 : 0);

/** Files of a plan that its check can't find, because no backup had them or Backblaze's part isn't there yet. */
export const expectedOf = ({ sums, left, order_count: orders, is_trial: isTrial, has_arrived: hasArrived }: Recovery): number =>
  sums.nowhere[0] + (orders > 0 && !isTrial && hasArrived ? 0 : sums.backblaze[0]) + left[0];

/** How a comparison went, for the page of all tools. `at` in seconds since 1970. */
export interface LastCheck { version: 1; at: number; same: number; wrong: number }
/** What nobody could expect: neither files without a backup nor those that changed after it. */
export const wrongOf = (r: Checked, expected = 0, outdated = 0): number =>
  Math.max(0, (r.different?.files ?? 0) - outdated) + Math.max(0, (r.missing?.files ?? 0) - expected) + (r.unreadable?.files ?? 0);
export const lastCheckOf = (at: number, r: Checked, expected = 0, outdated = 0): LastCheck => ({ version: 1, at, same: (r.same ?? 0) + (r.unproven?.files ?? 0), wrong: wrongOf(r, expected, outdated) });
export const isWhole = (r: Checked): boolean => !r.error && !r.stopped;

export const driveName = (path: string): string => withoutEnd(path) || path;
/** A folder of a drive as a path. */
export function pathOn(drive: string, folder: string): string {
  const separator = separatorOf(drive);
  if (!folder) return drive;
  return `${drive.endsWith(separator) ? drive : drive + separator}${folder.split("/").join(separator)}`;
}
/** Drives with a list, whose files are known. */
export const withList = (drives: readonly ListedDrive[]): readonly ListedDrive[] => drives.filter((d) => d.on && d.list && !d.list.for_now);
