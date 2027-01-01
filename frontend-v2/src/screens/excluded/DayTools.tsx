import { ArrowsClockwise, CaretLeft, CaretRight, HardDrives } from "@phosphor-icons/react";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import { allDrives, type DrivesState, scanNow } from "@/data/drives";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { useDesign } from "@/look/design";
import { Button } from "@/ui/Button";
import { Choice } from "@/ui/Choice";
import { cn } from "@/ui/cn";
import { showPanel } from "@/ui/panel/open";
import { Panel, useClosePanel } from "@/ui/panel/Panel";
import type { ToolItem } from "@/ui/toolbar/Toolbar";
import { showPro } from "@/ui/pro";
import { beside, type Day, dayEntries, dayName, daysQuery, type OnDrive, openDay } from "./days";

const NO_DAYS: readonly Day[] = [];

/** Where to go: a day, or two of them to be compared. 0 is now. */
type Go = (day: number, to?: number) => void;

/** The days a drive can be shown at, and the toolbar's way through them. */
export function useDays(repo: string, on: OnDrive | null, open: number, go: Go, other = 0): { days: readonly Day[]; tools: ToolItem[]; timeline: boolean } {
  const { t } = useTranslation("excluded");
  const { data: days = NO_DAYS } = useTabQuery({ ...daysQuery(repo, on?.id ?? ""), enabled: on !== null });
  const timeline = useDesign<"list" | "timeline">("days", "list") === "timeline";
  if (!on || !days.length) return { days, tools: [], timeline };
  const { earlier, later } = beside(days, open, on.now);
  const shown = days.find((d) => d.number === open);
  const against = days.find((d) => d.number === other);
  const step = (id: "earlier" | "later", to: Day | "now" | null): ToolItem => ({
    id, end: true, button: t(`days.${id}`), icon: id === "earlier" ? CaretLeft : CaretRight, iconOnly: true, leaves: 1.5, testId: `day-${id}`,
    off: to ? null : t(id === "earlier" ? "days.noEarlier" : "days.noLater"), tip: `${t(`days.${id}`)}: ${dayName(to === "now" || !to ? undefined : to)}`, run: () => { if (to === "now") go(0); else if (to) openDay(to, go); },
  });
  const compare = { id: "compare", label: t("days.compare"), testId: "compare-days", run: () => showCompare(days, open, go) };
  const list: ToolItem = {
    id: "day", end: true, menu: open && !shown ? t("days.gone") : against ? t("days.two", { from: dayName(shown), to: dayName(against) }) : dayName(shown), tip: t("days.tip"),
    // While an earlier day shows, the row always says so
    ...(open ? { undo: { label: t("then.back"), testId: "back-to-now", run: () => go(0) } } : { leaves: 5 }),
    testId: "day", entries: [...dayEntries(days, open, go), "line", compare],
  };
  // The arrows come last, so that they stay in place while the name of the day changes
  return { days, tools: [...(timeline && !open ? [] : [list]), step("earlier", earlier), step("later", later)], timeline };
}

/** Scanning the drive that is open, or all of them on their list, and the page that sets them up. */
export function useDriveTools(state: DrivesState | undefined, here: string | null | undefined, atTop: boolean, onSetup: () => void): ToolItem[] {
  const { t } = useTranslation("drives");
  if (!state) return [];
  const mayScan = state.set_up && (!!here || (atTop && allDrives(state).some((d) => d.on)));
  return [
    ...(mayScan ? [{ id: "scan", end: true, leaves: 3, button: t("scan"), icon: ArrowsClockwise, tip: t("scanTip"), testId: "scan-now", run: () => void scanNow(here ? [here] : []) }] : []),
    ...(state.available ? [{ id: "drives", end: true, leaves: 4, button: t(state.set_up ? "title.later" : "setUp"), icon: HardDrives, testId: "drives-setup-open", run: onSetup }] : []),
  ];
}

/** All days on a line, the recent ones further apart. */
export function Timeline({ days, open, go }: { days: readonly Day[]; open: number; go: Go }) {
  const { t } = useTranslation("excluded");
  const [now] = useState(() => Date.now() / 1000);
  const oldest = days.at(-1);
  if (!oldest) return null;
  const far = (at: number) => Math.log1p(Math.max(0, now - at) / 3600);
  const placeOf = (at: number) => 100 - (far(at) / far(oldest.at)) * 100;
  const dot = (key: number, place: number, name: string, day?: Day) => (
    <button key={key} type="button" title={name} aria-label={name} aria-pressed={key === open} onClick={() => (day ? openDay(day, go) : go(key))} style={{ left: `${place}%` }}
      className={cn("absolute top-1/2 -translate-1/2 rounded-full border-2 hover:border-fg touch:size-5", key === open ? "z-1 size-3.5 border-fg bg-fg" : "size-2.5 border-muted bg-surface")} />
  );
  const shown = days.find((d) => d.number === open);
  return (
    <div data-testid="timeline" className="shrink-0 rounded border border-bd bg-surface px-4 pt-2 pb-1.5">
      <div className="relative h-5">
        <span className="absolute inset-x-0 top-1/2 h-0.5 -translate-y-1/2 bg-bd" />
        {days.map((d) => dot(d.number, placeOf(d.at), `${dayName(d)} · ${format.size(d.bytes)}`, d))}
        {dot(0, 100, t("days.now"))}
      </div>
      <div className="grid grid-cols-3 text-(length:--fs-xs) text-muted">
        <span>{dayName(oldest)}</span><span className="text-center font-medium text-fg">{shown && shown !== oldest ? dayName(shown) : ""}</span><span className="text-end">{t("days.now")}</span>
      </div>
    </div>
  );
}

function CompareButton({ from, to, needsPro, go }: { from: number; to: number; needsPro: boolean; go: Go }) {
  const { t } = useTranslation("excluded");
  const close = useClosePanel();
  // Whichever way round they were chosen. Numbers grow, and now comes last
  const [first, last] = to === 0 || (from !== 0 && from < to) ? [from, to] : [to, from];
  return <Button look="primary" disabled={from === to} onClick={() => { if (needsPro) return showPro("history"); close(); go(first, last); }}>{t("days.compareNow")}</Button>;
}

function Compare({ days, open, go, onClose }: { days: readonly Day[]; open: number; go: Go; onClose: () => void }) {
  const { t } = useTranslation("excluded");
  const needsPro = (day: number) => days.some((d) => d.number === day && d.needs_pro);
  const [from, setFrom] = useState(open || (days[1]?.needs_pro === false ? days[1] : days[0])?.number || 0);
  const [to, setTo] = useState(0);
  const choices = [{ id: "0", label: t("days.now") }, ...days.map((d) => ({ id: String(d.number), label: d.needs_pro ? t("days.pro", { day: dayName(d) }) : dayName(d) }))];
  const field = (id: "from" | "to", value: number, set: (day: number) => void) => (
    <div className="flex flex-col gap-1 text-xs font-medium">{t(`days.${id}`)}<Choice label={t(`days.${id}`)} value={String(value)} choices={choices} onChoose={(next) => set(Number(next))} /></div>
  );
  return (
    <Panel id="compare-days" size="small" title={t("days.compareTitle")} onClose={onClose} footer={{ end: <CompareButton from={from} to={to} needsPro={needsPro(from) || needsPro(to)} go={go} /> }}>
      <div className="grid gap-3 p-4">{field("from", from, setFrom)}{field("to", to, setTo)}</div>
    </Panel>
  );
}
const showCompare = (days: readonly Day[], open: number, go: Go): void => showPanel((close) => <Compare days={days} open={open} go={go} onClose={close} />);
