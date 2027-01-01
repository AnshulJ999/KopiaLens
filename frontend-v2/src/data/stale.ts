import type { QueryClient, QueryKey } from "@tanstack/react-query";
import { isArea, madeFrom } from "./areas";

/** Things that happen to a repository and make some of the app's answers out of date. */
export type DataEvent =
  /** A new index is in use. Space figures change here, not when a delete finishes. */
  | { type: "index-published"; repo: string }
  /** Snapshots were created, pinned or deleted. */
  | { type: "snapshots-changed"; repo: string; created?: boolean }
  | { type: "policies-changed"; repo: string }
  /** Maintenance ran, or kopia was asked something about the whole repository. */
  | { type: "repository-checked"; repo: string }
  | { type: "backblaze-refreshed"; repo: string };

export function isStaleAfter(event: DataEvent, key: QueryKey): boolean {
  const [area, repo] = key;
  if (!isArea(area)) return false;
  // Whatever is open there, it compares the disks with every repository, by the rules of each
  if (area === "excluded") return event.type === "index-published" || event.type === "policies-changed" || event.type === "backblaze-refreshed";
  if (repo !== event.repo) return false;
  const source = madeFrom(area);
  switch (event.type) {
    case "index-published": return source === "index" || source === "snapshots";
    case "snapshots-changed": return source === "snapshots" || (area === "dashboard" && !!event.created);
    case "policies-changed": return source === "policies" || area === "simulate";
    case "repository-checked": return area === "stats";
    case "backblaze-refreshed": return source === "backblaze";
  }
}

/**
 * Marks what an event made out of date. The open view loads again at once with its rows kept in
 * place; a view opened later loads when it is opened.
 *
 * `hold`: rows are selected or a panel is open, so nothing on screen may move. Returns true when the
 * open view now shows older data, which is when the "Index updated · Reload" chip appears. Policies
 * don't wait: the user has just changed one and looks at what shows it.
 */
export function markStale(client: QueryClient, event: DataEvent, hold = false): boolean {
  const waits = hold && event.type !== "policies-changed";
  const predicate = ({ queryKey }: { queryKey: QueryKey }) => isStaleAfter(event, queryKey);
  const held = waits && client.getQueryCache().findAll({ type: "active", predicate }).length > 0;
  void client.invalidateQueries({ predicate, refetchType: waits ? "none" : "active" });
  return held;
}

/** The chip was clicked: load what was held back. */
export const reloadHeld = (client: QueryClient): Promise<void> =>
  client.refetchQueries({ type: "active", stale: true });
