import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import { appKey } from "./areas";

interface HelpInfo {
  version: string;
  update: { version: string; beta: boolean; available: boolean; latest: string | null; latest_beta: boolean };
}

/** This KopiaLens's version, and whether a newer one is out. */
export const helpQuery = queryOptions({
  queryKey: appKey("help"),
  queryFn: ({ signal }) => api.get("/api/help/info", { signal }) as Promise<HelpInfo>,
  staleTime: Infinity,
});

export const versionName = ({ version, beta }: { version: string; beta: boolean }): string => version + (beta ? " Beta" : "");
