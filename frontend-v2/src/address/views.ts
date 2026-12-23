import { create } from "zustand";

export type Value = string | number | boolean;
/** What a tab shows, as far as it differs from how the tab opens: exactly what its address says. */
export type Values = Readonly<Record<string, Value>>;

/** Every tab's inputs by "repository/tab", so going back to a tab finds it as it was. */
export const useViews = create<Readonly<Record<string, Values>>>()(() => ({}));

export const viewKey = (repo: string, tab: string): string => `${repo}/${tab}`;
export const viewNow = (repo: string, tab: string): Values => useViews.getState()[viewKey(repo, tab)] ?? {};

export function keepView(repo: string, tab: string, values: Values): void {
  if (JSON.stringify(viewNow(repo, tab)) !== JSON.stringify(values)) useViews.setState({ [viewKey(repo, tab)]: values });
}

/** The parts of an address that say which panel is open over the tab. */
const PANEL = new Set(["panel", "path", "in"]);

export function searchValues(search: Record<string, unknown>): Record<string, Value> {
  return Object.fromEntries(Object.entries(search).filter((entry): entry is [string, Value] => ["string", "number", "boolean"].includes(typeof entry[1])));
}

export const withoutPanel = (search: Values): Values => Object.fromEntries(Object.entries(search).filter(([name]) => !PANEL.has(name)));
