import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { folderOf, useSourceName } from "@/data/owners";
import { withoutEnd } from "@/format/paths";
import { rulesQuery } from "./data";

interface Why { rule: string; kind: string | null; owner: string | null; anchor: string | null; name: string | null; via?: string | null }

/** In a sentence: which rule leaves something out, and where that stands. */
export function useLeftOutBy(repo: string): (why: Why) => string {
  const { t } = useTranslation("thing");
  const sourceName = useSourceName(repo);
  return (why) => {
    const where = why.kind === "ignore_file" ? t("rules.inFile", { name: why.name ?? t("rules.anIgnoreFile"), folder: why.anchor ?? "" })
      : why.kind === "root" && (why.owner === "global" || why.owner === "(global)") ? t("rules.inGlobal")
        : t("rules.inPolicy", { source: (why.owner && sourceName(why.owner)) || why.anchor || "" });
    const via = why.via?.split("/").pop();
    return via ? t("rules.leftOutVia", { rule: why.rule, where, folder: via }) : t("rules.leftOutBy", { rule: why.rule, where });
  };
}

/** In a sentence: which rules reach a path, and which one leaves it out. */
export function useRulesLine(repo: string, source: string, path: string, folder: boolean): string {
  const { t } = useTranslation("thing");
  const sourceName = useSourceName(repo);
  const leftOutBy = useLeftOutBy(repo);
  // A folder around whole backups has no rules of its own
  const isAround = folder && withoutEnd(path).length < withoutEnd(folderOf(source)).length;
  const { data, error } = useQuery(rulesQuery(repo, isAround ? "" : source, path, folder));
  if (isAround) return t("rules.around");
  if (error) return t("rules.failed");
  if (!data) return "…";
  const { origin, owner, rule_count: count, excluded, why } = data;
  if (origin === "none") return t("rules.none");
  const ownerName = (name: string | null) => (name === "global" ? t("rules.global") : name ? sourceName(name) : "");
  const list = origin === "own" ? t("rules.own", { count }) : t("rules.inherited", { count, from: ownerName(owner) });
  if (!excluded) return `${list} · ${t("rules.noneMatch")}`;
  return why ? `${leftOutBy({ ...why, owner: why.kind === "root" ? owner : why.owner })} ${t("rules.stillHeld")}` : `${list} · ${t("rules.leftOut")}`;
}
