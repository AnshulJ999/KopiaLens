import { useTranslation } from "react-i18next";
import { openTab } from "@/address/view";
import { useTabQuery } from "@/data/tabQuery";
import * as format from "@/format/format";
import { churnQuery, sessionsQuery } from "@/screens/backblaze/queries";
import { Note } from "@/ui/parts";
import type { CardProps } from "./cards";

const SHOWN = 6;
/** How deep folders are told apart, and how many are asked for, so that some are left once the gone ones are out. */
const LOOK = { top: 40, depth: 3, collapse: true };

const Row = ({ name, middle, end, open, isPath }: { name: string; middle: string; end: string; open: () => void; isPath?: boolean }) => (
  <li className="border-b border-bd-soft last:border-b-0">
    <button type="button" onClick={open} className="flex w-full items-center gap-3 rounded px-1 py-1.5 text-left text-xs hover:bg-hover touch:min-h-11">
      <span className="min-w-0 flex-1 truncate" title={name} translate={isPath ? "no" : undefined}>{name}</span>
      <span className="shrink-0 text-muted tabular-nums">{middle}</span><span className="w-20 shrink-0 text-right tabular-nums">{end}</span>
    </button>
  </li>
);

const DAY = 86_400_000;
/** "Today", "Yesterday", or the date. Backblaze writes its days as 2026-12-30. */
function useDayName(now: number): (day: string) => string {
  const { t } = useTranslation("backblaze");
  const midday = (at: number) => new Date(at).setHours(12, 0, 0, 0);
  return (day) => {
    const at = new Date(`${day}T12:00:00`).getTime();
    const ago = Math.round((midday(now) - at) / DAY);
    return ago === 0 ? t("day.today") : ago === 1 ? t("day.yesterday") : format.day(at / 1000);
  };
}

/** What Backblaze backed up on each of the last days. */
export function BackedUpLately({ home, now }: CardProps) {
  const { t } = useTranslation(["overview", "files"]);
  const repo = home ?? "";
  const { data } = useTabQuery({ ...sessionsQuery(repo), enabled: home !== null });
  const nameOf = useDayName(now);
  const days = (data?.backup_days ?? []).filter((d) => d.files).slice(0, SHOWN);
  if (!data) return <Note className="kl-late py-1">{t("overview:recent.reading")}</Note>;
  if (!days.length) return <Note className="py-1">{t("overview:recent.none")}</Note>;
  return <ul>{days.map((d) => <Row key={d.day} name={nameOf(d.day)} middle={t("files:count", { count: d.files ?? 0, shown: format.count(d.files ?? 0) })} end={format.size(d.bytes ?? 0)} open={() => openTab(repo, "sessions")} />)}</ul>;
}

/** The folders most of the new files came from. */
export function MostNew({ home }: CardProps) {
  const { t } = useTranslation(["overview", "files"]);
  const repo = home ?? "";
  const { data } = useTabQuery({ ...churnQuery(repo, LOOK), enabled: home !== null });
  const folders = (data?.rows ?? []).filter((r) => r.status === "active").toSorted((a, b) => b.count - a.count).slice(0, SHOWN);
  if (!data) return <Note className="kl-late py-1">{t("overview:recent.reading")}</Note>;
  if (!folders.length) return <Note className="py-1">{t("overview:recent.nothingNew")}</Note>;
  return <ul>{folders.map((r) => <Row key={r.folder} isPath name={r.folder} middle={t("files:count", { count: r.count, shown: format.count(r.count) })} end={`${format.fixed(r.pct, 1)}%`} open={() => openTab(repo, "churn")} />)}</ul>;
}
