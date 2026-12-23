import { useTranslation } from "react-i18next";
import { EVERY_SOURCE, folderKey, type OwnerFilter, useSourceName } from "@/data/owners";
import type { ToolItem } from "@/ui/toolbar/Toolbar";

/** Whose backups to show, where there is more than one computer. */
export function useOwnerItem({ offered, value, mine, others, choose }: OwnerFilter): ToolItem[] {
  const { t } = useTranslation("dashboard");
  if (!offered) return [];
  return [{
    id: "owner", choice: t("owners.label"), tip: t("owners.label"), testId: "owner-filter", leaves: 3, value, onChoose: choose,
    choices: [{ id: "all", label: t("owners.all") }, { id: "me", label: mine ? t("owners.mine", { owner: mine }) : t("owners.me") }, ...others.map((o) => ({ id: o, label: o }))],
  }];
}

/** "All sources" and then each of them, by folder. */
export function useSourceChoices(repo: string, sources: readonly string[]): { id: string; label: string }[] {
  const { t } = useTranslation("snapshots");
  const sourceName = useSourceName(repo);
  return [{ id: EVERY_SOURCE, label: t("allSources") }, ...sources.toSorted((a, b) => folderKey(a).localeCompare(folderKey(b))).map((s) => ({ id: s, label: sourceName(s) }))];
}
