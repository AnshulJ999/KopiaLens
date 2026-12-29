import { useTranslation } from "react-i18next";
import * as format from "@/format/format";
import { cn } from "@/ui/cn";
import { Note } from "@/ui/parts";
import { daysLeft, letterOf } from "../facts/disks";
import type { BackupPlace } from "../facts/places";
import type { CardProps } from "./cards";

const DAY = 86_400;
const WEEK = 7;
const WIDTH = 96;
const HEIGHT = 20;

/** Its size over the last week, from the smallest to the biggest. */
function Line({ sizes, now }: { sizes: BackupPlace["sizes"]; now: number }) {
  const from = now / 1000 - WEEK * DAY;
  const week = sizes.flatMap(([at = 0, bytes = 0]) => (at >= from ? [{ at, bytes }] : []));
  const bytes = week.map((s) => s.bytes);
  const [low, high] = [Math.min(...bytes), Math.max(...bytes)];
  if (week.length < 2 || high === low) return null;
  const points = week.map((s) => `${((s.at - from) / (WEEK * DAY) * WIDTH).toFixed(1)},${(HEIGHT - 1 - (s.bytes - low) / (high - low) * (HEIGHT - 2)).toFixed(1)}`);
  return <svg aria-hidden width={WIDTH} height={HEIGHT} className="shrink-0 text-fg/60 phone:hidden"><polyline points={points.join(" ")} fill="none" stroke="currentColor" strokeWidth={1.5} strokeLinejoin="round" /></svg>;
}



const MONTH = 30.4;
const SOON = 60;

/** How much each repository grew in a week, and roughly when its disk is full. */
export function Growth({ places, now }: CardProps) {
  const { t } = useTranslation("overview");
  const known = places.filter((p) => p.kind === "kopia" && !p.isNew);
  const until = (days: number) => (days < 2 * WEEK ? t("growth.days", { count: Math.max(1, Math.round(days)) }) : days < 2 * MONTH ? t("growth.weeks", { count: Math.round(days / WEEK) })
    : days < 24 * MONTH ? t("growth.months", { count: Math.round(days / MONTH) }) : null);
  if (!known.length) return <Note>{t("growth.none")}</Note>;
  if (known.every((p) => p.growth === undefined)) return <Note>{t("growth.notYet")}</Note>;
  return (
    <ul>
      {known.map((p) => {
        const days = daysLeft(p, known);
        const soon = days === null ? null : until(days);
        const drive = letterOf(p);
        const says = drive ? soon === null ? t("growth.years", { drive }) : t("growth.full", { drive, when: soon }) : soon === null ? t("growth.yearsDisk") : t("growth.fullDisk", { when: soon });
        return (
          <li key={p.id} data-testid={`growth-${p.id}`} className="flex items-center gap-3 border-b border-bd-soft py-1.5 text-xs last:border-b-0">
            <span className="min-w-0 flex-1">
              <span className="block truncate font-medium" translate="no">{p.name}</span>
              {days !== null && <span className={cn("block text-muted", days < SOON && "text-warn")}>{says}</span>}
            </span>
            <Line sizes={p.growth === undefined ? [] : p.sizes} now={now} />
            <span className={cn("w-24 shrink-0 text-right tabular-nums", p.growth === undefined && "text-muted")}>
              {p.growth === undefined ? t("growth.unknown") : `${p.growth > 0 ? "+" : ""}${format.size(p.growth)}`}
            </span>
          </li>
        );
      })}
    </ul>
  );
}
