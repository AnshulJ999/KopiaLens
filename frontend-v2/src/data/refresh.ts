import { useEffect, useEffectEvent } from "react";
import { api } from "@/api/client";
import { useTabOpen } from "@/shell/tabOpen";
import { queryClient } from "./client";

let ofOpenScreen: (() => Promise<unknown>) | null = null;

/** What the header's Refresh does for the open screen, where reading its answers again isn't enough or isn't about this repository. */
export function useRefresh(run: () => Promise<unknown>): void {
  const open = useTabOpen();
  const now = useEffectEvent(run);
  useEffect(() => {
    if (!open) return;
    const mine = () => now();
    ofOpenScreen = mine;
    return () => { if (ofOpenScreen === mine) ofOpenScreen = null; };
  }, [open]);
}

/** Reads kopia's snapshot list again, then loads the open screen with it. */
export async function refreshRepo(repo: string): Promise<void> {
  const began = Date.now();
  await api.get("/api/sources", { query: { repo, force: true } });
  await ofOpenScreen?.();
  // What the screen has just asked for is new. What isn't on screen loads again when it is looked at.
  await queryClient.invalidateQueries({ predicate: ({ queryKey, state }) => queryKey[1] === repo && state.dataUpdatedAt < began });
}
