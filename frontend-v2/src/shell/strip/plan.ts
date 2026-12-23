import type { Fit } from "@/ui/fit/useFit";

export interface StripParts {
  /** In the user's order. */
  tabs: readonly string[];
  openTab: string;
  /** In the order shown. `news`: it has something to say (queued, out of date, an error). */
  repos: readonly { id: string; news: boolean }[];
  openRepo: string;
  pauses: readonly string[];
}

export interface StripPlan {
  tabs: string[];
  moreTabs: string[];
  pauses: "full" | "short" | "none";
  repos: { id: string; form: "full" | "short" }[];
  /** Repositories behind the "+N repos" chip. */
  restRepos: string[];
  /** One chip stands for every repository and pause. */
  one: "full" | "dot" | null;
}

const GAP = 6;
const APART = 16; // between the tabs and the chips

/**
 * What the strip shows in the room it has. Always one row, and the tabs matter most: the chips give
 * way completely, one small step at a time, before a tab moves into "More". The open tab never does.
 */
export function planStrip({ room, widths }: Fit, parts: StripParts, always: "one" | "none" | null = null): StripPlan {
  const { tabs, openTab, repos, openRepo, pauses } = parts;
  const w = (name: string) => widths[name] ?? 0;
  const row = (names: string[]) => names.reduce((sum, name) => sum + w(name), 0) + GAP * Math.max(0, names.length - 1);

  const chipNames = (p: StripPlan): string[] => {
    if (p.one) return [`one:${p.one}`];
    return [
      ...(p.pauses === "none" ? [] : pauses.map((id) => `pause:${id}:${p.pauses}`)),
      ...p.repos.map(({ id, form }) => `repo:${id}:${form}`),
      ...(p.restRepos.length ? ["rest"] : []),
    ];
  };
  const tabNames = (p: StripPlan) => [...p.tabs.map((t) => `tab:${t}`), ...(p.moreTabs.length ? ["more"] : [])];
  const fits = (p: StripPlan) => {
    const chips = chipNames(p);
    return row(tabNames(p)) + (chips.length ? APART + row(chips) : 0) <= room;
  };

  let plan: StripPlan = {
    tabs: [...tabs], moreTabs: [], pauses: "full",
    repos: repos.map(({ id }) => ({ id, form: "full" })), restRepos: [], one: null,
  };
  const nothing = repos.length + pauses.length === 0;
  if (always === "none" || nothing) plan = { ...plan, pauses: "none", repos: [], one: null };
  else if (always === "one") plan = { ...plan, one: "full" };
  if (!room || fits(plan)) return plan;

  if (!plan.one && plan.pauses !== "none") {
    plan = { ...plan, pauses: "short" };
    // Least important first: healthy ones from the end, then the open one, then those with news.
    const rank = (r: { id: string; news: boolean }) => (r.news ? 2 : r.id === openRepo ? 1 : 0);
    const leaving = repos.map((r, i) => ({ ...r, i })).toSorted((a, b) => rank(a) - rank(b) || b.i - a.i);
    for (const { id } of leaving) {
      if (fits(plan)) return plan;
      plan = { ...plan, repos: plan.repos.map((r) => (r.id === id ? { id, form: "short" } : r)) };
    }
    for (const { id } of leaving.filter((r) => !r.news)) {
      if (fits(plan)) return plan;
      plan = { ...plan, repos: plan.repos.filter((r) => r.id !== id), restRepos: [...plan.restRepos, id] };
    }
    if (fits(plan)) return plan;
    plan = { ...plan, one: "full" };
  }
  if (plan.one) {
    if (fits(plan)) return plan;
    plan = { ...plan, one: "dot" };
  }
  for (const tab of tabs.toReversed()) {
    if (fits(plan)) return plan;
    if (tab !== openTab) plan = { ...plan, tabs: plan.tabs.filter((t) => t !== tab), moreTabs: [tab, ...plan.moreTabs] };
  }
  return plan;
}
