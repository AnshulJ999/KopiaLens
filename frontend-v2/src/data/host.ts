import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import { appKey } from "./areas";

interface Host {
  os: string;
  docker: boolean;
  /** Folders can be opened on the computer KopiaLens runs on, for someone sitting at it. */
  can_open: boolean;
  /** What that computer's own is called: "Explorer", "Finder". */
  file_manager?: string;
  /** "native": that computer's own folder window can be shown to whoever is asking. */
  folder_picker?: string;
}

export const hostQuery = queryOptions({
  queryKey: appKey("host"),
  queryFn: ({ signal }) => api.get("/api/app/host", { signal }) as Promise<Host>,
  staleTime: Infinity,
});
