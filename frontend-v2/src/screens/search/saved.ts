import { useTranslation } from "react-i18next";
import { savePrefs, usePref } from "@/state/prefs";
import { ask as question } from "@/ui/confirm/confirm";
import type { MenuEntry } from "@/ui/menu/entries";
import { notifyFailure, notifyInfo } from "@/ui/notice";
import { useKeptLayout } from "@/ui/table/layouts";
import { type Ask, EVERY_REPO, SEARCH, type SearchView } from "./data";

/** How a list was shown that the address doesn't say. */
interface Choices { search_kind: string; search_sort: string; search_dir: string; search_dedupe: boolean; search_words: string; recent_backup: string }
interface SavedSearch {
  name: string;
  /** Where one is about a source, the repository that has it. */
  repo: string | null;
  view: Partial<SearchView>;
  choices: Choices;
}
interface SavedSearches { version: 1; list: SavedSearch[] }

const byName = (a: SavedSearch, b: SavedSearch) => a.name.localeCompare(b.name);
const isSame = (a: SavedSearch) => (b: SavedSearch) => a.name === b.name && a.repo === b.repo;

/** The part of the "…" menu with the searches that were saved. */
export function useSavedSearches(repo: string, ask: Ask, change: (part: Partial<SearchView>) => void): MenuEntry[] {
  const { t } = useTranslation("search");
  const [kept, keep] = useKeptLayout<SavedSearches>("searches");
  const here = (kept?.list ?? []).filter((s) => !s.repo || s.repo === repo).toSorted(byName);
  const save = async () => {
    const { page: _page, view: _view, ...now } = ask.view;
    const view = Object.fromEntries(Object.entries(now).filter(([name, value]) => value !== SEARCH[name as keyof SearchView]));
    const answer = await question({ title: t("saved.save"), confirm: t("saved.confirm"), input: { label: t("saved.name"), value: now.q } });
    const name = String(answer?.value ?? "").trim();
    if (!name) return;
    const made: SavedSearch = {
      name, view, repo: now.source && now.source !== EVERY_REPO ? repo : null,
      choices: { search_kind: ask.kind, search_sort: ask.sort, search_dir: ask.descending ? "desc" : "asc", search_dedupe: ask.dedupe, search_words: ask.words, recent_backup: ask.recent },
    };
    keep((before) => ({ version: 1, list: [...(before?.list ?? []).filter((s) => !isSame(made)(s)), made] }));
    notifyInfo(t("saved.done", { name }));
  };
  const open = ({ view, choices }: SavedSearch) => {
    savePrefs({ ...choices }).catch(notifyFailure);
    change({ ...SEARCH, ...view });
  };
  return [
    { heading: t("saved.title") },
    ...here.map((s): MenuEntry => ({ id: `saved-${s.name}`, label: s.name, testId: "saved-search", run: () => open(s) })),
    { id: "save-search", label: `${t("saved.save")}…`, testId: "save-search", run: () => void save() },
    ...(here.length ? [{
      id: "forget-search", label: t("saved.remove"), testId: "forget-search",
      more: here.map((s): MenuEntry => ({ id: s.name, label: s.name, testId: "forget-one", run: () => keep((before) => ({ version: 1, list: (before?.list ?? []).filter((x) => !isSame(s)(x)) })) })),
    }] : []),
  ];
}

export type Words = "any" | "together";
/** What several words beside each other mean. */
export const useWords = (): Words => (usePref("search_words") === "together" ? "together" : "any");

/** The choice of that, for a search's "…" menu. */
export function useWordChoice(onChoose?: () => void): MenuEntry[] {
  const { t } = useTranslation("search");
  const words = useWords();
  return [
    { heading: t("words.title") },
    ...(["any", "together"] as const).map((id): MenuEntry => ({
      id: `words-${id}`, label: t(`words.${id}`), checked: words === id, testId: `words-${id}`,
      run: () => { savePrefs({ search_words: id }).catch(notifyFailure); onChoose?.(); },
    })),
  ];
}
