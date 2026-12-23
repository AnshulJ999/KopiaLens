import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { appQuery } from "@/data/app";
import { showAddRepository } from "@/panels/repository/Repository";
import { Button } from "@/ui/Button";
import { Callout } from "@/ui/parts";
import { Between } from "../Row";

/** On top of a section that is about kopia, while only Backblaze is set up. */
export function NeedsKopia() {
  const { t } = useTranslation("repos");
  const { data: has = true } = useQuery({ ...appQuery, select: (s) => s.repos.some((r) => r.kind !== "backblaze") });
  if (has) return null;
  return <Between><Callout className="flex flex-wrap items-center gap-2" data-testid="needs-kopia"><span className="min-w-0 flex-1">{t("needsKopia")}</span><Button onClick={showAddRepository}>{t("add.button")}</Button></Callout></Between>;
}
