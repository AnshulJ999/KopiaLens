import { queryOptions } from "@tanstack/react-query";
import { create } from "zustand";
import { api } from "@/api/client";
import { type ApiEvent, onApiEvent } from "@/api/events";
import { appKey } from "./areas";
import { queryClient } from "./client";
import { licenceQuery } from "./permissions";

/** A settings file that was damaged when KopiaLens started, and what it did about it. */
export interface FileNotice { id: string; file: string; kind: string; backup_at?: string | number; kept_as?: string }
/** An index that was damaged and switched to an older copy. */
export interface IndexNotice { id: string; repo: string; version_at?: string | number }

export const fileNoticesQuery = queryOptions({
  queryKey: appKey("file-notices"),
  queryFn: async ({ signal }) => (await api.get("/api/config-backups", { signal }) as { notices?: FileNotice[] }).notices ?? [],
  staleTime: Infinity,
});
export const indexNoticesQuery = queryOptions({
  queryKey: appKey("index-notices"),
  queryFn: async ({ signal }) => (await api.get("/api/index/notices", { signal }) as { notices?: IndexNotice[] }).notices ?? [],
  staleTime: Infinity,
});

export async function dismissFileNotice(id: string): Promise<void> {
  queryClient.setQueryData(fileNoticesQuery.queryKey, (all) => all?.filter((n) => n.id !== id));
  await api.post("/api/config-backups/notices/{notice_id}/dismiss", undefined, { path: { notice_id: id } });
}
export async function dismissIndexNotice(id: string): Promise<void> {
  queryClient.setQueryData(indexNoticesQuery.queryKey, (all) => all?.filter((n) => n.id !== id));
  await api.post("/api/index/notices/{notice_id}/dismiss", undefined, { path: { notice_id: id } });
}

type Unlisted = Extract<ApiEvent, { type: "listing-failed" }>;

/** What a request ran into that concerns the whole app. */
export const useTrouble = create<{ locked: boolean; unlisted: Unlisted[] }>()(() => ({ locked: false, unlisted: [] }));
export const dismissUnlisted = (repo: string): void => useTrouble.setState((s) => ({ unlisted: s.unlisted.filter((n) => n.repo !== repo) }));

onApiEvent((event) => {
  if (event.type === "locked") useTrouble.setState({ locked: true });
  if (event.type === "listing-failed") useTrouble.setState((s) => ({ unlisted: [event, ...s.unlisted.filter((n) => n.repo !== event.repo)] }));
  if (event.type === "licence-refused") void queryClient.invalidateQueries({ queryKey: licenceQuery.queryKey });
});
