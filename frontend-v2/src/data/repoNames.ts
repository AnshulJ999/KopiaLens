import { useQuery } from "@tanstack/react-query";
import { i18next } from "@/text/i18n";
import { appQuery, type Repo } from "./app";
import { queryClient } from "./client";

/** A repository's short name; "Repo 2" or "BZ" when it was never given one. Never its full name, which is often long. */
export const shortName = (id: string, repos: readonly Repo[]): string =>
  repos.find((r) => r.id === id)?.short_name || (id === "bz" ? "BZ" : i18next.t("common:repoNumber", { id }));

/** The same, for something that happens on a click. */
export const shortNameNow = (id: string): string => shortName(id, queryClient.getQueryData(appQuery.queryKey)?.repos ?? []);

/**
 * What badges, columns and notices call a repository: its short name, or the full one when Settings >
 * Appearance says so. Menus to choose from always show the full name.
 */
export function useRepoLabel(): (id: string) => string {
  const { data } = useQuery(appQuery);
  const repos = data?.repos ?? [];
  const full = data?.settings.kopialens?.repo_labels === "full";
  return (id) => (full && repos.find((r) => r.id === id)?.name) || shortName(id, repos);
}
