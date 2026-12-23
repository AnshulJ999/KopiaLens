import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { appKey } from "./areas";
import { queryClient } from "./client";

export type Mount = Answer<"/api/actions/mounts", "get">["mounts"][number];

/** Snapshots that are mounted as a drive or folder now, of every repository. */
export const mountsQuery = queryOptions({
  queryKey: appKey("mounts"),
  queryFn: async ({ signal }) => (await api.get("/api/actions/mounts", { signal })).mounts,
});
const reload = () => queryClient.invalidateQueries({ queryKey: mountsQuery.queryKey });

export const unmount = (pid: number): Promise<void> => api.post("/api/actions/unmount", { pid }).then(reload);
export const unmountAll = (): Promise<void> => api.post("/api/actions/unmount-all").then(reload);
export const openMount = (pid: number): Promise<unknown> => api.post("/api/actions/mount-browse", { pid }).finally(reload);
