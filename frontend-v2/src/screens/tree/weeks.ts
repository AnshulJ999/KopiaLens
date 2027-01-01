import { useTranslation } from "react-i18next";
import * as format from "@/format/format";
import { useNow } from "@/look/now";

const DAY = 86_400_000;
const WEEKS = 12;

const iso = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;

/** The last weeks, each named by its last day (a Sunday), which is how the server is asked for one. */
export function useWeeks(): { id: string; label: string }[] {
  const { t } = useTranslation("tree");
  const today = new Date(useNow(DAY / 24));
  return Array.from({ length: WEEKS }, (_, i) => {
    const end = new Date(today.getFullYear(), today.getMonth(), today.getDate() + ((7 - today.getDay()) % 7) - 7 * i);
    const start = new Date(end.getFullYear(), end.getMonth(), end.getDate() - 6);
    const range = { from: format.shortDay(start), to: format.shortDay(end) };
    return { id: iso(end), label: t(i ? "week.range" : "week.current", range) };
  });
}
