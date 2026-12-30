import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer, Body } from "@/api/schema";
import { notifyFailure } from "@/ui/notice";
import { appKey } from "./areas";
import { queryClient } from "./client";

/** The lists of the drives: what was chosen for them, how they stand, and what goes on. */
export type DrivesState = Answer<"/api/drives", "get">;
export type ListedDrive = DrivesState["drives"][number];
export type OtherComputer = DrivesState["computers"][number];
export type FolderChoice = ListedDrive["folders"][number];
export type Work = DrivesState["work"][number] & { computer?: OtherComputer };
export type Setup = Body<"/api/drives/setup", "post">;

export const allDrives = (s: DrivesState): ListedDrive[] => [...s.drives, ...s.computers.flatMap((c) => c.drives)];
export const allWork = (s: DrivesState): Work[] => [...s.work, ...s.computers.flatMap((computer) => computer.work.map((w) => ({ ...w, computer })))];

const AT_WORK = 1500;

export const drivesStateQuery = queryOptions({
  queryKey: appKey("drives"),
  queryFn: ({ signal }) => api.get("/api/drives", { signal }),
  refetchInterval: ({ state: { data } }) => (data && allWork(data).length ? AT_WORK : false),
});

/** What the files of each drive are to the backups, as it was worked out last. The server makes newer figures behind the answer. */
export const driveSumsQuery = queryOptions({
  queryKey: ["excluded", "", "sums"] as const,
  queryFn: ({ signal }) => api.get("/api/drives/sums", { signal }),
  // The server makes them anew at most every half hour, and says nothing when it has
  refetchInterval: ({ state: { data } }) => (data?.refreshing ? 2 * AT_WORK : 5 * 60_000),
});

/** What the Excluded tab shows is made from the lists. */
export const reloadExcluded = (): Promise<void> => queryClient.invalidateQueries({ queryKey: ["excluded"] });
const again = () => queryClient.invalidateQueries({ queryKey: drivesStateQuery.queryKey });

function take(state: DrivesState): void {
  queryClient.setQueryData(drivesStateQuery.queryKey, state);
  void reloadExcluded();
}

export const saveDrives = (setup: Setup): Promise<void> => api.post("/api/drives/setup", setup).then(take);
/** Lists some drives now, or all of them. */
export const scanNow = (drives: string[] = []): Promise<void> => api.post("/api/drives/scan", { drives }).then(again, notifyFailure);
export const stopWork = ({ id, computer }: Work): Promise<void> => api.post("/api/drives/stop", { id, ...(computer && { computer: computer.id }) }).then(again, notifyFailure);
export const pauseReading = (drive: string, paused: boolean): Promise<void> => api.post("/api/drives/pause", { drive, paused }).then(take, notifyFailure);
export const trustDrive = (drive: string, snapshot: number): Promise<void> => api.post("/api/drives/trust", { drive, snapshot }).then(take, notifyFailure);

/** Other computers that send the lists of their drives, and this one where it does. */
export const helpersQuery = queryOptions({ queryKey: appKey("helpers"), queryFn: ({ signal }) => api.get("/api/helpers", { signal }) });
const helpersAgain = () => Promise.all([queryClient.invalidateQueries({ queryKey: helpersQuery.queryKey }), again(), reloadExcluded()]).then(() => undefined);

export const newCode = () => api.post("/api/helpers/code");
export const editComputer = (id: string, change: { name?: string; host?: string }): Promise<void> => api.post("/api/helpers/edit", { id, ...change }).then(helpersAgain);
/** `lists`: also what it has sent. Otherwise its last lists stay to look at. */
export const removeComputer = (id: string, lists: boolean): Promise<void> => api.post("/api/helpers/remove", { id, lists }).then(helpersAgain);
export const joinOther = (address: string, code: string): Promise<void> => api.post("/api/helpers/join", { address, code }).then(helpersAgain);
export const leaveOther = (): Promise<void> => api.post("/api/helpers/leave").then(helpersAgain);
