import { type Repo, type RepoKind, repoKind } from "@/data/app";
import { designNow } from "@/look/design";

/** Where the user is: one tab of one repository. */
export interface Place {
  repo: string;
  tab: string;
}

/** `id` is the name saved in the tab order setting; `slug` is the word in the address. */
export interface Tab {
  id: string;
  slug: string;
}

const tabs = (...slugs: string[]): Tab[] => slugs.map((slug) => ({ id: slug, slug }));

const TABS: Record<RepoKind, Tab[]> = {
  kopia: [
    ...tabs("dashboard", "snapshots", "tree", "search", "churn", "excluded"),
    { id: "stats", slug: "repository" },
    ...tabs("policies", "tasks", "logs"),
  ],
  server: tabs("snapshots", "policies", "tasks", "logs"),
  backblaze: ["dashboard", "search", "tree", "excluded", "exclusions", "churn", "queue", "sessions", "health"]
    .map((slug) => ({ id: `bz-${slug}`, slug })),
};

/** The page about all backups. It is the same in every repository, and comes first. */
const OVERVIEW: Tab = { id: "overview", slug: "overview" };
const offeredIn = (kind: RepoKind, hasOverview: boolean): Tab[] => [...(hasOverview ? [OVERVIEW] : []), ...TABS[kind]];

/** A page of a repository that is no tab: a button leads to it, and it leads back. */
const PAGES: readonly string[] = ["new-backup"];
export const isPage = (kind: RepoKind, slug: string | undefined): boolean =>
  kind === "kopia" && slug !== undefined && PAGES.includes(slug) && designNow("newback", "on") === "on";

/** The tabs of a repository, in the order the user dragged them into. */
export function tabsOf(kind: RepoKind, order: readonly string[] = [], hasOverview = true): Tab[] {
  const at = (tab: Tab) => {
    const i = order.indexOf(tab.id);
    return i >= 0 ? i : tab === OVERVIEW ? -1 : order.length;
  };
  return offeredIn(kind, hasOverview).toSorted((a, b) => at(a) - at(b));
}

/**
 * The place to open for what an address asked for. A repository or tab that no longer exists falls
 * back to the nearest one that does. Null when no repository is connected.
 */
export function placeFor(repos: readonly Repo[], wanted: Partial<Place>, lastRepo?: string): Place | null {
  const find = (id: string | undefined) => repos.find((r) => r.id === id);
  const repo = find(wanted.repo) ?? find(lastRepo) ?? repos.find((r) => r.kind !== "backblaze") ?? repos[0];
  if (!repo) return null;
  if (wanted.tab && isPage(repoKind(repo), wanted.tab)) return { repo: repo.id, tab: wanted.tab };
  const offered = offeredIn(repoKind(repo), designNow("newdash", "on") === "on");
  const tab = offered.find((t) => t.slug === wanted.tab) ?? offered[0];
  return tab ? { repo: repo.id, tab: tab.slug } : null;
}
