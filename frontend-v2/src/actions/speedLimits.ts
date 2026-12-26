import type { SpeedLimits } from "@/data/stats";
import * as format from "@/format/format";
import { i18next } from "@/text/i18n";

/** "Upload 5 MB/s, download 20 MB/s" */
export function limitsInWords({ upload, download }: SpeedLimits): string {
  const [up, down] = [upload, download].map((bytes) => (bytes ? i18next.t("repository:limits.speed", { size: format.size(bytes) }) : ""));
  if (up && down) return i18next.t("repository:limits.both", { up, down });
  if (up) return i18next.t("repository:limits.onlyUp", { up });
  return down ? i18next.t("repository:limits.onlyDown", { down }) : i18next.t("repository:limits.no");
}
