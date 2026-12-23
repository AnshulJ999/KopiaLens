import { useQuery } from "@tanstack/react-query";
import { api } from "@/api/client";
import { queryClient } from "@/data/client";
import { appQuery } from "@/data/app";

/**
 * Saves how the app looks and behaves for this user. Preferences live in KopiaLens, never only in the
 * browser, so every window and every browser agrees. Send only what changed: a whole copy would
 * overwrite what another window saved in the meantime.
 */
export async function savePrefs(changed: Record<string, unknown>): Promise<void> {
  queryClient.setQueryData(appQuery.queryKey, (state) => state && {
    ...state,
    settings: { ...state.settings, kopialens: { ...state.settings.kopialens, ...changed } },
  });
  await api.post("/api/settings", { kopialens: changed });
}

/** One saved preference as it is now; undefined when it was never set. What it may hold is for the caller to check. */
export const usePref = (name: string): unknown => useQuery({ ...appQuery, select: (s) => s.settings.kopialens?.[name] }).data;

/** The repository a bare address opens next time. */
export const saveLastRepo = (repo: string) => api.post("/api/settings", { last_repo: repo });
