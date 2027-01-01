import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { engineQuery } from "@/data/engine";
import * as format from "@/format/format";

/** Who runs a repository's maintenance right now and since when, in a sentence. Empty when nobody on this computer does. */
export function useMaintenanceNow(repo: string): string {
  const { t } = useTranslation("maintenance");
  const { data: run } = useQuery({ ...engineQuery, select: (s) => s.repos.find((r) => r.repo === repo)?.maintenance ?? null });
  return run ? t(run.full ? "now.full" : "now.quick", { app: run.label, when: format.began(run.since) }) : "";
}
