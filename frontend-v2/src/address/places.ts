import { type AppState, type RepoKind, repoKind } from "@/data/app";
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
    // Saved orders know it by the name it had when it was the first page.
    { id: "dashboard", slug: "sources" },
    ...tabs("snapshots", "tree", "search", "churn", "excluded"),
    { id: "stats", slug: "repository" },
    ...tabs("policies", "tools", "tasks", "logs"),
  ],
  server: tabs("snapshots", "policies", "tasks", "logs"),
  backblaze: [{ id: "bz-dashboard", slug: "drives" }, ...["search", "tree", "excluded", "exclusions", "churn", "queue", "sessions", "health", "tools"].map((slug) => ({ id: `bz-${slug}`, slug }))],
};

/** The tab with the table of everything that is backed up: a repository's folders, or Backblaze's drives. */
export const tableOf = (kind: RepoKind): string => (kind === "backblaze" ? "drives" : kind === "server" ? "snapshots" : "sources");

/** Tabs that show the same thing for a repository and for Backblaze under two names. The others share theirs. */
const TWINS: readonly (readonly [kopia: string, backblaze: string])[] = [["sources", "drives"], ["policies", "exclusions"], ["repository", "health"], ["tasks", "queue"], ["logs", "sessions"]];
/** Where someone on `tab` finds the same after going from one kind of backups to the other. */
export function twinOf(tab: string, to: RepoKind): string {
  if (to === "backblaze") return tab === "snapshots" ? "drives" : TWINS.find(([kopia]) => kopia === tab)?.[1] ?? tab;
  return TWINS.find(([, backblaze]) => backblaze === tab)?.[0] ?? tab;
}

/** The page about all backups. It is the same in every repository, and comes first. */
const OVERVIEW: Tab = { id: "overview", slug: "dashboard" };
const offeredIn = (kind: RepoKind, hasOverview: boolean): Tab[] => [...(hasOverview ? [OVERVIEW] : []), ...TABS[kind]];

/** A page of a repository that is no tab: a button leads to it, and it leads back. */
const PAGES: readonly string[] = ["new-backup"];
export const isPage = (kind: RepoKind, slug: string | undefined): boolean =>
  kind === "kopia" && slug !== undefined && PAGES.includes(slug) && designNow("newback", "on") === "on";

/** The tabs of a repository, in the order the user dragged them into. One that is new since then follows the tab it usually follows. */
export function tabsOf(kind: RepoKind, order: readonly string[] = [], hasOverview = true): Tab[] {
  const offered = offeredIn(kind, hasOverview);
  const at = (tab: Tab): number => {
    const i = order.indexOf(tab.id);
    if (i >= 0) return i;
    const before = offered[offered.indexOf(tab) - 1];
    return before && order.length ? at(before) + 0.01 : -1;
  };
  return order.length ? offered.toSorted((a, b) => at(a) - at(b)) : offered;
}

/** The tab KopiaLens opens on (Settings > General). `last`: the one that was open last, in this browser. */
function startTab(kind: RepoKind, { settings }: AppState, last: string): string | undefined {
  const start = settings.kopialens?.start_page;
  if (start === "last") return twinOf(last, kind);
  return start === "sources" ? tableOf(kind) : typeof start === "string" ? start : undefined;
}

/**
 * The place to open for what an address asked for. A repository or tab that no longer exists falls
 * back to the nearest one that does, and an address without a tab opens the one the settings name.
 * Null when no repository is connected.
 */
export function placeFor(app: AppState, wanted: Partial<Place>, lastTab: string): Place | null {
  const { repos, settings } = app;
  const find = (id: string | undefined) => repos.find((r) => r.id === id);
  const repo = find(wanted.repo) ?? find(settings.last_repo) ?? repos.find((r) => r.kind !== "backblaze") ?? repos[0];
  if (!repo) return null;
  if (wanted.tab && isPage(repoKind(repo), wanted.tab)) return { repo: repo.id, tab: wanted.tab };
  const offered = offeredIn(repoKind(repo), designNow("newdash", "on") === "on");
  const slug = wanted.tab ?? startTab(repoKind(repo), app, lastTab);
  const tab = offered.find((t) => t.slug === slug) ?? offered[0];
  return tab ? { repo: repo.id, tab: tab.slug } : null;
}
