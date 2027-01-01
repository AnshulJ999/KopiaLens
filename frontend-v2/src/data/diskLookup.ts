import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import { appKey } from "./areas";

/** What finds files on this computer's disks: Everything, KopiaLens's own scan, or nothing. */
export const diskLookupQuery = queryOptions({
  queryKey: appKey("disk-lookup"),
  queryFn: ({ signal }) => api.get("/api/disk-lookup", { signal }),
});
