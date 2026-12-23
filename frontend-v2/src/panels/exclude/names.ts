import { useTranslation } from "react-i18next";
import { useSourceName } from "@/data/owners";
import type { Target } from "./data";

/** What a policy is called: "Global", a source's folder, or "user@computer". */
export function usePolicyName(repo: string): (target: string) => string {
  const { t } = useTranslation("exclude");
  const sourceName = useSourceName(repo);
  return (target) => (target === "global" ? t("global") : target.includes(":") ? sourceName(target) : target);
}

/** A new policy replaces the rules it got from the one above, unless they are copied into it. */
export const isChild = (target: Target): boolean => target.role === "child";
