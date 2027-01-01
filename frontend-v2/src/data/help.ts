import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import { appKey } from "./areas";

/** This KopiaLens's version, and whether a newer one is out. */
export const helpQuery = queryOptions({
  queryKey: appKey("help"),
  queryFn: ({ signal }) => api.get("/api/help/info", { signal }),
  staleTime: Infinity,
});

/** What changed in the update that is out, or in this version since its changes were last shown. */
export const changesQuery = (of: "installed" | "update") => queryOptions({
  queryKey: appKey("changes", of),
  queryFn: ({ signal }) => api.get("/api/help/changes", { query: { of }, signal }),
  staleTime: Infinity,
  retry: false,
});

export const versionName = ({ version, beta }: { version: string; beta: boolean }): string => version + (beta ? " Beta" : "");
