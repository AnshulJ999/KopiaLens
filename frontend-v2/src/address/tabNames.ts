import { useTranslation } from "react-i18next";
import type { RepoKind } from "@/data/app";
import { useDesign } from "@/look/design";
import { tableOf } from "./places";

/** What a tab is called. With the page about all backups there, the list of one repository's folders gives it the name "Dashboard". */
export function useTabName(kind: RepoKind | undefined): (slug: string) => string {
  const { t } = useTranslation("shell");
  const hasOverview = useDesign<"on" | "off">("newdash", "on") === "on";
  const names = useDesign<"dashboard" | "home">("dashnames", "dashboard");
  return (slug) => {
    if (slug === "dashboard") return t(names === "home" ? "tabs.home" : "tabs.dashboard");
    // Without that page, or where it is called Home, the table keeps the name it had.
    if (slug === tableOf(kind ?? "kopia") && slug !== "snapshots" && !(hasOverview && names === "dashboard")) return t("tabs.dashboard");
    return t(`tabs.${slug}` as "tabs.dashboard");
  };
}
