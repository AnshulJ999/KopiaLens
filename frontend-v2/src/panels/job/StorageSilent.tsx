import { useTranslation } from "react-i18next";
import * as format from "@/format/format";
import { useNow } from "@/look/now";
import { Callout } from "@/ui/parts";

/** A backup goes on although its storage is gone, which nothing else would tell. `since`: in seconds. */
export function StorageSilent({ since }: { since: number }) {
  const { t } = useTranslation("jobs");
  const today = new Date(useNow(60_000)).toDateString();
  const at = new Date(since * 1000);
  return <Callout data-testid="storage-silent">{t("storageSilent", { time: at.toDateString() === today ? format.clock(at) : format.moment(since) })}</Callout>;
}
