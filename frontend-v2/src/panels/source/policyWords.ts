import { useTranslation } from "react-i18next";
import type { PolicySummary } from "@/data/newSnapshot";

const UNITS = [[86_400, "day"], [3600, "hour"], [60, "minute"], [1, "second"]] as const;

/** What a policy says about when backups run and what is kept, in a few words. */
export function usePolicyWords() {
  const { t } = useTranslation("sources");
  const every = (seconds: number): string => {
    const [span, unit] = UNITS.find(([s]) => seconds % s === 0) ?? UNITS[3];
    return t(`policy.every.${unit}`, { count: seconds / span });
  };
  return {
    every,
    /** `cron`: how a cron line reads; as it is written when nothing else is known. */
    schedule: (p: PolicySummary, cron: (line: string) => string = (line) => line): string => {
      const when = [...(p.interval ? [every(p.interval)] : []), ...(p.times ?? []).map((time) => t("policy.at", { time })), ...(p.cron ?? []).map(cron)].join(", ");
      return p.manual ? t("policy.manual") : when || t("policy.none");
    },
    keeps: (p: PolicySummary): string => Object.entries(p.retention ?? {}).map(([kind, n]) => `${n} ${kind}`).join(", ") || t("policy.everything"),
  };
}
