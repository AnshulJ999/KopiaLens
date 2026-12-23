import { appQuery, repoKind } from "@/data/app";
import { queryClient } from "@/data/client";
import { saveLastRepo } from "@/state/prefs";
import { router } from "./router";
import { keepView, useViews, type Value, type Values, viewKey, viewNow } from "./views";

const openPlace = () => router.state.matches.at(-1)?.params as { repo?: string; tab?: string } | undefined;

/** Goes to a tab as it was left, or with `view` when given. */
export function openTab(repo: string, tab: string, view: Values = viewNow(repo, tab)): void {
  void router.navigate({ to: "/$repo/$tab", params: { repo, tab }, search: view });
}

/** Goes to another repository and stays on the same tab where it has one. What was searched for goes along. */
export function openRepo(repo: string): void {
  const { repos = [] } = queryClient.getQueryData(appQuery.queryKey) ?? {};
  const isBackblaze = (id: string | undefined) => { const found = repos.find((r) => r.id === id); return !!found && repoKind(found) === "backblaze"; };
  const open = openPlace();
  void saveLastRepo(repo);
  if (!open?.tab || !open.repo || isBackblaze(open.repo) !== isBackblaze(repo)) return void router.navigate({ to: "/$repo", params: { repo } });
  if (open.tab === "search") {
    const { q: _before, ...view } = viewNow(repo, "search");
    const { q } = viewNow(open.repo, "search");
    keepView(repo, "search", { ...view, ...(q !== undefined && { q }) });
  }
  openTab(repo, open.tab);
}

/**
 * Changes some of a tab's inputs; what equals its default leaves the address. `step`: the user went
 * somewhere, such as into a folder, so the browser's Back returns from it.
 */
export function changeView<V extends Values>(repo: string, tab: string, defaults: V, change: Partial<V>, step = false): void {
  const all: Record<string, Value | undefined> = { ...viewNow(repo, tab), ...change };
  const next = Object.fromEntries(Object.entries(all).filter((entry): entry is [string, Value] => entry[1] !== undefined && entry[1] !== defaults[entry[0]]));
  keepView(repo, tab, next);
  const open = openPlace();
  if (open?.repo === repo && open.tab === tab) void router.navigate({ to: "/$repo/$tab", params: { repo, tab }, search: next, replace: !step });
}

/** A tab's inputs, kept in the address and while other tabs are open. `defaults` must stay the same object. */
export function useView<V extends Values>(repo: string, tab: string, defaults: V): [view: V, change: (change: Partial<V>, step?: boolean) => void] {
  const saved = useViews((all) => all[viewKey(repo, tab)]);
  // An address can be typed by hand: a value of another kind is read as the kind the tab expects.
  const read = Object.entries(saved ?? {}).flatMap(([name, value]) => {
    const usual = defaults[name];
    if (usual === undefined) return [];
    return [[name, typeof usual === "string" ? String(value) : typeof usual === typeof value ? value : usual]];
  });
  return [{ ...defaults, ...Object.fromEntries(read) as Partial<V> }, (change, step) => changeView(repo, tab, defaults, change, step)];
}
