import { useTranslation } from "react-i18next";
import * as format from "@/format/format";

const DAY = 86_400_000;
const MONTH = 30.4 * DAY;
/** Bars that still have room beside each other. */
const MOST = 72;

type Unit = "day" | "week" | "month" | "year";
/** The first moment of the day, week, month, or year a time is in, `back` of them earlier. */
function startOf(time: number, unit: Unit, back = 0): number {
  const d = new Date(time);
  if (unit === "year") return new Date(d.getFullYear() - back, 0, 1).getTime();
  if (unit === "month") return new Date(d.getFullYear(), d.getMonth() - back, 1).getTime();
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() - (unit === "week" ? (d.getDay() + 6) % 7 + 7 * back : back)).getTime();
}
const unitFor = (span: number): Unit => (span < 45 * DAY ? "day" : span < 12 * MONTH ? "week" : span < MOST * MONTH ? "month" : "year");

/** When the snapshots were made, and which of them stay: a bar for each day, week, month, or year. */
export function Timeline({ snapshots }: { snapshots: readonly { start_time: string; kept: boolean }[] }) {
  const { t } = useTranslation("simulate");
  const times = snapshots.map((s) => ({ at: format.toDate(s.start_time).getTime(), kept: s.kept })).filter((s) => !Number.isNaN(s.at));
  if (!times.length) return null;
  const [first, last] = [Math.min(...times.map((s) => s.at)), Math.max(...times.map((s) => s.at))];
  const unit = unitFor(last - first);
  const bars: { from: number; stay: number; go: number }[] = [];
  for (let back = 0, from = startOf(last, unit); bars.length < MOST * 2; from = startOf(last, unit, ++back)) {
    bars.unshift({ from, stay: 0, go: 0 });
    if (from <= first) break;
  }
  for (const { at, kept } of times) {
    const bar = bars.findLast((b) => b.from <= at) ?? bars[0];
    if (bar) bar[kept ? "stay" : "go"]++;
  }
  const most = Math.max(...bars.map((b) => b.stay + b.go));
  // Small numbers stay visible beside large ones.
  const height = (n: number) => `${Math.sqrt(n / most) * 100}%`;
  return (
    <figure data-testid="simulate-timeline" aria-label={t("timeline.label", { stay: times.filter((s) => s.kept).length, go: times.filter((s) => !s.kept).length })} style={{ maxWidth: `max(18rem, ${bars.length * 1.75}rem)` }} className="flex min-w-0 flex-col justify-end gap-1">
      <div aria-hidden className="flex h-14 items-end gap-px">
        {bars.map(({ from, stay, go }) => (
          <span key={from} title={stay + go ? t(`timeline.${unit}`, { when: format.day(from / 1000), stay, go }) : undefined} className="flex h-full min-w-0 flex-1 flex-col justify-end hover:bg-hover">
            {stay + go > 0 && (
              <span className="flex min-h-1 flex-col overflow-hidden rounded-t-[2px]" style={{ height: height(stay + go) }}>
                {go > 0 && <span className="bg-danger-solid/75" style={{ flexGrow: go }} />}{stay > 0 && <span className="bg-ok-solid/85" style={{ flexGrow: stay }} />}
              </span>
            )}
          </span>
        ))}
      </div>
      <figcaption className="flex justify-between gap-3 border-t border-bd pt-0.5 text-(length:--fs-xs) text-muted">
        <span>{format.day(first / 1000)}</span>
        <span className="flex gap-3"><span className="flex items-center gap-1"><span className="size-2 rounded-[2px] bg-ok-solid/85" />{t("kept")}</span><span className="flex items-center gap-1"><span className="size-2 rounded-[2px] bg-danger-solid/75" />{t("deleted")}</span></span>
        <span>{format.day(last / 1000)}</span>
      </figcaption>
    </figure>
  );
}
