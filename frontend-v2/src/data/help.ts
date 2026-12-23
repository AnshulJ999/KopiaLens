import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import { appKey } from "./areas";

/** This KopiaLens's version, and whether a newer one is out. */
export const helpQuery = queryOptions({
  queryKey: appKey("help"),
  queryFn: ({ signal }) => api.get("/api/help/info", { signal }),
  staleTime: Infinity,
});

export const versionName = ({ version, beta }: { version: string; beta: boolean }): string => version + (beta ? " Beta" : "");
