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

/** The repository a bare address opens next time. */
export const saveLastRepo = (repo: string) => api.post("/api/settings", { last_repo: repo });
