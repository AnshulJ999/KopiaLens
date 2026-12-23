import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { appQuery } from "@/data/app";
import { appKey } from "@/data/areas";
import { queryClient } from "@/data/client";
import { freshnessQuery } from "@/data/freshness";

const again = (...inputs: string[]) => queryClient.invalidateQueries({ queryKey: appKey(...inputs) });

export const aboutQuery = queryOptions({ queryKey: appKey("about"), queryFn: ({ signal }) => api.get("/api/app/about", { signal }) });
export const usagePreviewQuery = queryOptions({ queryKey: appKey("usage-preview"), queryFn: ({ signal }) => api.get("/api/help/usage-preview", { signal }), retry: false });

/** Whether KopiaLens starts when this computer does. The desktop app holds that, and answers after a moment. */
export const autostartQuery = queryOptions({ queryKey: appKey("autostart"), queryFn: ({ signal }) => api.get("/api/app/autostart", { signal }), retry: false });
export async function setAutostart(on: boolean): Promise<"done" | "silent" | "refused"> {
  let state = await api.post("/api/app/autostart", { on });
  for (let i = 0; i < 20 && state.pending; i++) {
    await new Promise((done) => setTimeout(done, 500));
    state = await api.get("/api/app/autostart");
  }
  queryClient.setQueryData(autostartQuery.queryKey, state);
  return state.pending ? "silent" : state.on === on ? "done" : "refused";
}

/** Which program reads what is on the disk here, asked anew. */
export const diskLookupQuery = queryOptions({ queryKey: appKey("disk-lookup"), queryFn: ({ signal }) => api.get("/api/disk-lookup", { query: { refresh: true }, signal }) });
export const computersQuery = queryOptions({ queryKey: appKey("disk-computers"), queryFn: ({ signal }) => api.get("/api/disk-lookup/computers", { signal }), select: (d) => d.computers });
export interface DiskPlace { path: string; backup_path: string; computer: string }

export type IndexCopies = Answer<"/api/index/backups", "get">;
export const indexCopiesQuery = queryOptions({
  queryKey: appKey("index-copies"),
  queryFn: ({ signal }) => api.get("/api/index/backups", { signal }),
  refetchInterval: ({ state: { data } }) => (data?.copying ? 2000 : false),
});
export const copyIndexNow = (): Promise<unknown> => api.post("/api/index/backups/copy").then(() => again("index-copies"));

/** Until when automatic indexing waits. */
export const pauseQuery = queryOptions({ queryKey: appKey("index-pause"), queryFn: ({ signal }) => api.get("/api/index/pause", { signal }) });
const pauseChanged = (state: Answer<"/api/index/pause", "get">) => {
  queryClient.setQueryData(pauseQuery.queryKey, state);
  void queryClient.invalidateQueries({ queryKey: freshnessQuery.queryKey });
};
export const pauseIndexing = (hours: number): Promise<void> => api.post("/api/index/pause", { hours }).then(pauseChanged);
export const resumeIndexing = (): Promise<void> => api.post("/api/index/resume").then(pauseChanged);

/** The copies KopiaLens makes of its own settings. */
export type ConfigCopies = Answer<"/api/config-backups", "get">;
export type ConfigCopy = ConfigCopies["backups"][number];
export const configCopiesQuery = queryOptions({ queryKey: appKey("config-copies"), queryFn: ({ signal }) => api.get("/api/config-backups", { signal }) });
export const configPlanQuery = (id: string) => queryOptions({
  queryKey: appKey("config-plan", id),
  queryFn: ({ signal }) => api.get("/api/config-backups/{backup_id}/preview", { path: { backup_id: id }, signal }),
  staleTime: 0,
});
export const reloadConfigCopies = (): Promise<void> => again("config-copies");

/** kopia's own notification profiles, which live in the repository. */
export type Profiles = Answer<"/api/notify/profiles", "get">["profiles"];
export const profilesQuery = (repo: string) => queryOptions({
  queryKey: appKey("notify-profiles", repo),
  queryFn: ({ signal }) => api.get("/api/notify/profiles", { query: { repo }, signal }),
  select: (d) => d.profiles,
  retry: false,
});
export const reloadProfiles = (repo: string): Promise<void> => again("notify-profiles", repo);

export const accessQuery = queryOptions({ queryKey: appKey("access"), queryFn: ({ signal }) => api.get("/api/access", { signal }) });
export const tokensQuery = queryOptions({ queryKey: appKey("tokens"), queryFn: ({ signal }) => api.get("/api/tokens", { signal }) });

export const reloadSettings = (): Promise<void> => queryClient.invalidateQueries({ queryKey: appQuery.queryKey });
