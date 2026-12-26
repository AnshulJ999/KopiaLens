import { CheckCircle, CircleNotch, Cloud, Database, Pause, Warning } from "@phosphor-icons/react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { TabLink } from "@/address/TabLink";
import * as format from "@/format/format";
import { useDesign } from "@/look/design";
import { cn } from "@/ui/cn";
import type { BackupPlace } from "../facts/places";
import { DAYS, dayStart, type Run } from "../facts/runs";
import type { CardProps } from "./cards";

const PILL = "inline-flex shrink-0 items-center gap-1 rounded-full border px-1.5 py-px text-(length:--fs-xs) whitespace-nowrap";

/** How a place is doing, in a word or two. */
function State({ place }: { place: BackupPlace }) {
  const { t } = useTranslation("overview");
  const { engine, late, failed, uploading, last } = place;
  const mine = engine?.choice === "kopialens";
  if (mine && !engine.until_restart && (engine.state === "blocked" || engine.state === "failed")) return <span className={cn(PILL, "border-danger-bd bg-danger-bg text-danger")}><Warning size={12} />{t("state.stopped")}</span>;
  if (failed) return <span className={cn(PILL, "border-warn-bd text-warn")}><Warning size={12} />{t("state.unknown")}</span>;
  if (engine?.state === "paused") return <span className={cn(PILL, "border-warn-bd text-warn")}><Pause size={12} weight="bold" />{t("state.paused")}</span>;
  if (engine?.state === "maintenance") return <span className={cn(PILL, "border-bd text-muted")}><Pause size={12} />{t("state.maintenance")}</span>;
  if (late.length) return <span className={cn(PILL, "border-warn-bd text-warn")}><Warning size={12} />{t("state.late", { count: late.length })}</span>;
  if (uploading) return <span className={cn(PILL, "border-bd text-muted")}><CircleNotch size={12} />{t("state.uploading")}</span>;
  return last && <span className={cn(PILL, "border-ok-bd bg-ok-bg text-ok")}><CheckCircle size={12} />{t("state.fine")}</span>;
}

/** The width of a day's mark with the gap behind it. */
const MARK = 10;
/** A mark for each of the last days: whether anything was backed up on it. */
function Days({ runs, now }: { runs: readonly Run[] | undefined; now: number }) {
  const { t } = useTranslation("overview");
  const days = Array.from({ length: DAYS }, (_, i) => dayStart(now, DAYS - 1 - i));
  const counts = days.map((from, i) => { const until = days[i + 1] ?? Infinity; return runs?.filter((r) => r.at >= from && r.at < until).length ?? 0; });
  return (
    <svg role="img" width={DAYS * MARK} height={14} aria-label={runs ? t("days.label", { count: counts.filter(Boolean).length, days: DAYS }) : t("days.loading")} className={cn("shrink-0", !runs && "animate-pulse")}>
      {days.map((from, i) => {
        const count = counts[i] ?? 0;
        return <rect key={from} x={i * MARK} width={MARK - 2} height={14} rx={2} className={count ? "fill-ok-solid/80" : "fill-bd"}>{runs && <title>{`${format.day(from / 1000)} · ${t("days.backups", { count })}`}</title>}</rect>;
      })}
    </svg>
  );
}

const by = (place: BackupPlace) => (place.engine && place.engine.engine !== "none" ? place.engine.engine : null);
const APPS = ["kopiaui", "blinkdisk", "kopia", "kopialens"] as const;

/** What the card and the row say alike. */
function useWords(place: BackupPlace, now: number) {
  const { t } = useTranslation(["overview", "backups"]);
  const { last, next, uploading, sources, drives, kind } = place;
  const app = APPS.find((a) => a === by(place));
  return {
    what: kind === "backblaze" ? drives !== null && t("overview:drives", { count: drives }) : sources && t("overview:folders", { count: sources.length }),
    last: last ? t("overview:last", { when: format.ago(last / 1000, now) }) : !place.isLoading && t("overview:never"),
    next: uploading ? t("overview:toUpload", { count: uploading.files, size: format.size(uploading.bytes) }) : next ? t("overview:next", { when: format.ago(next / 1000, now) }) : null,
    by: app && t("overview:by", { app: t(`backups:app.${app}`) }),
  };
}

const Dotted = ({ parts }: { parts: readonly (ReactNode | false | null | undefined)[] }) => parts.filter(Boolean).map((part, i) => <span key={i}>{i > 0 && " · "}{part}</span>);

const KindIcon = ({ place }: { place: BackupPlace }) => { const Icon = place.kind === "backblaze" ? Cloud : Database; return <Icon size={16} className="shrink-0 text-muted" />; };

/** The disk a repository is on: its own part, what else is there, and what is free. */
function Disk({ place: { held, disk } }: { place: BackupPlace }) {
  const { t } = useTranslation("overview");
  if (!disk || held === null) return null;
  const share = (bytes: number) => `${Math.min(100, Math.max(0, bytes / disk.size * 100))}%`;
  const other = Math.max(0, disk.size - disk.free - held);
  return (
    <div title={t("disk.tip", { held: format.size(held), other: format.size(other), free: format.size(disk.free) })} className="flex h-1.5 gap-px overflow-hidden rounded-full bg-bd-soft">
      <span style={{ width: share(held) }} className="bg-fg/65" /><span style={{ width: share(other) }} className="bg-fg/20" />
    </div>
  );
}

function PlaceCard({ place, runs, now }: { place: BackupPlace; runs: readonly Run[] | undefined; now: number }) {
  const { t } = useTranslation("overview");
  const words = useWords(place, now);
  return (
    <TabLink repo={place.id} tab="dashboard" data-testid={`place-${place.id}`}
      className={cn("tap flex min-w-0 flex-col gap-1.5 rounded-md border border-bd-soft bg-canvas p-3 text-left hover:border-bd hover:bg-hover", place.isLoading && "opacity-60")}>
      <span className="flex items-center gap-2"><KindIcon place={place} /><b className="min-w-0 flex-1 truncate font-semibold" title={place.name} translate="no">{place.name}</b></span>
      <span className="flex min-h-5 items-center gap-2 text-xs text-muted"><State place={place} /><span className="min-w-0 truncate" title={place.where ?? undefined}><Dotted parts={[words.what, place.where && <span translate="no">{place.where}</span>]} /></span></span>
      <span className="mt-0.5 flex items-end justify-between gap-2">
        {place.kind === "kopia" ? <Days runs={runs} now={now} /> : <span />}
        {place.held !== null && <b className="text-lg leading-none font-semibold tabular-nums">{format.size(place.held)}</b>}
      </span>
      {place.disk ? <Disk place={place} /> : <span className="h-1.5" />}
      <span className="flex justify-between gap-2 text-xs text-muted"><span>{words.last}</span>{place.disk && <span>{t("disk.free", { size: format.size(place.disk.free) })}</span>}</span>
      <span className="truncate text-xs text-muted"><Dotted parts={[words.next, words.by]} />&nbsp;</span>
    </TabLink>
  );
}

function PlaceRow({ place, runs, now }: { place: BackupPlace; runs: readonly Run[] | undefined; now: number }) {
  const words = useWords(place, now);
  return (
    <TabLink repo={place.id} tab="dashboard" data-testid={`place-${place.id}`} className="tap flex items-center gap-3 border-b border-bd-soft px-1 py-2 last:border-b-0 hover:bg-hover">
      <KindIcon place={place} />
      <span className="min-w-0 flex-1"><b className="block truncate font-medium" translate="no">{place.name}</b><span className="block truncate text-xs text-muted"><Dotted parts={[words.last, words.next]} /></span></span>
      {place.kind === "kopia" && <span className="phone:hidden"><Days runs={runs} now={now} /></span>}
      <span className="w-20 shrink-0 text-right text-sm tabular-nums">{place.held !== null && format.size(place.held)}</span>
      <span className="flex w-24 shrink-0 justify-end"><State place={place} /></span>
    </TabLink>
  );
}

/** Every place backups go to, each leading to what is backed up there. */
export function Places({ places, runs, now }: CardProps) {
  const as = useDesign<"cards" | "rows">("dashplaces", "cards");
  const all = places.map((place) => ({ place, runs: runs.get(place.id), now }));
  if (as === "rows") return <div>{all.map((p) => <PlaceRow key={p.place.id} {...p} />)}</div>;
  return <div className="grid grid-cols-[repeat(auto-fit,minmax(min(16rem,100%),1fr))] gap-2.5">{all.map((p) => <PlaceCard key={p.place.id} {...p} />)}</div>;
}
