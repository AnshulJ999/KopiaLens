import { keepPreviousData, queryOptions } from "@tanstack/react-query";
import { api } from "@/api/client";
import type { Answer } from "@/api/schema";
import { repoKey } from "@/data/areas";
import { queryClient } from "@/data/client";
import { type Filled, useFill } from "@/data/fill";

export type Churn = Answer<"/api/churn", "get">;

export const VIEWS = ["folder", "source", "ext"] as const;
export type View = (typeof VIEWS)[number];
export const DAYS = ["1", "3", "7", "30", "90", "180", "365"] as const;
export const DEPTHS = ["2", "3", "4", "5", "6", "7", "8"];

const LISTED = 400;
const ask = (repo: string, days: string, depth: string, refresh: boolean, signal?: AbortSignal) =>
  api.get("/api/churn", { query: { repo, days, depth, limit: LISTED, ...(refresh && { refresh: 1 }) }, signal });

/** One answer feeds all three views, so their figures always agree. */
export const churnQuery = (repo: string, days: string, depth: string) => queryOptions({
  queryKey: repoKey("churn", repo, days, depth),
  queryFn: ({ signal }) => ask(repo, days, depth, false, signal),
  placeholderData: keepPreviousData,
});
export const askAnew = (repo: string, days: string, depth: string) => ask(repo, days, depth, true);

type Stored = Readonly<Record<string, Filled<number>>>;
const storedKey = (repo: string) => repoKey("rowValues", repo, "folder-stored");
const askStored = (repo: string, folder: string, signal: AbortSignal) => api.fill.post("/api/folder/detail", { repo, prefix: folder }, { signal });

const ASK_AGAIN_AFTER = [3_000, 10_000, 30_000];
const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
/** The server answers with what it saved last and works out the new figure behind it: this fetches that one. */
async function replaceOld(repo: string, folder: string, signal: AbortSignal): Promise<void> {
  for (const wait of ASK_AGAIN_AFTER) {
    await pause(wait);
    if (signal.aborted) return;
    const now = await askStored(repo, folder, signal).catch(() => null);
    if (now && !now.stale) return void queryClient.setQueryData<Stored>(storedKey(repo), (all) => ({ ...all, [folder]: now.physical }));
  }
}

/** What every version of a folder takes, for the folders on screen, one at a time: each can take seconds. */
export function useStored(repo: string): { stored: Stored; onVisible: (rows: readonly { folder: string }[]) => void } {
  const { values, onVisible } = useFill<{ folder: string }, number>({
    key: storedKey(repo),
    idOf: (row) => row.folder,
    needs: () => true,
    batch: 1,
    ask: async ([row], signal) => {
      if (!row) return {};
      const { physical, stale } = await askStored(repo, row.folder, signal);
      if (stale) void replaceOld(repo, row.folder, signal);
      return { [row.folder]: physical };
    },
  });
  return { stored: values, onVisible };
}
