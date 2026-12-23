import { queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import { appKey } from "./areas";

export const hostQuery = queryOptions({
  queryKey: appKey("host"),
  queryFn: ({ signal }) => api.get("/api/app/host", { signal }),
  staleTime: Infinity,
});
