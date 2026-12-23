import { QueryClient } from "@tanstack/react-query";
import { ApiError } from "@/api/client";

const MINUTE = 60_000;

/**
 * A cached answer shows at once and loads again quietly once it is older than `staleTime` or an
 * event made it stale (data/stale.ts). An unchanged answer keeps its identity, so the table that
 * shows it does nothing.
 */
export const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: MINUTE,
      gcTime: 30 * MINUTE,
      refetchOnWindowFocus: false,
      // Only a request KopiaLens never answered is worth repeating by itself.
      retry: (failures, error) => failures < 2 && error instanceof ApiError && error.unreachable,
      retryDelay: 1500,
    },
  },
});
