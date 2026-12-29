import { useTranslation } from "react-i18next";
import { TabLink } from "@/address/TabLink";
import { useRepoLabel } from "@/data/repoNames";
import * as format from "@/format/format";
import { cn } from "@/ui/cn";
import { Note } from "@/ui/parts";
import { type BackupPlace, ms } from "../facts/places";
import type { CardProps } from "./cards";

/** What was done last, and under it what comes next. */
function Cell({ last, next, bad }: { last: string; next?: string | null; bad?: boolean }) {
  return <span className="min-w-0" title={[last, next].filter(Boolean).join(" · ")}><span className={cn("block truncate", bad && "text-warn")}>{last}</span>{next && <span className="block truncate text-(length:--fs-xs) text-muted phone:whitespace-normal">{next}</span>}</span>;
}

function Place({ place, label, now }: { place: BackupPlace; label: string; now: number }) {
  const { t } = useTranslation("overview");
  const { maintenance: m, indexed, away, isLoading } = place;
  const ago = (time: string | number | null | undefined) => { const at = ms(time); return at === null ? null : format.ago(Math.min(at, now) / 1000, now); };
  // A new repository has the year 1 there.
  const next = (time: string | null | undefined) => { const at = ms(time); return at === null || at <= 0 ? null : at > now ? t("next", { when: format.ago(at / 1000, now) }) : t("health.due"); };
  const isKopia = place.kind === "kopia";
  // Older kopia versions only say when maintenance last ran, not which kind.
  const quick = ago(m?.last_quick ?? (m?.last_full ? null : m?.last_run));
  const full = ago(m?.last_full);
  const failed = m?.last_full_success === false;
  const waiting = isLoading || (isKopia && !m && away === null && !place.isNew);
  return (
    <li className="border-b border-bd-soft last:border-b-0" data-testid={`health-${place.id}`}>
      <TabLink repo={place.id} tab={isKopia ? "repository" : "health"} className="tap grid grid-cols-[minmax(3.5rem,1fr)_repeat(3,minmax(0,1.6fr))] items-start gap-x-3 px-1 py-1.5 text-xs hover:bg-hover">
        <span className="truncate font-medium" title={place.name} translate="no">{label}</span>
        {isKopia
          ? <Cell last={quick ?? t(waiting ? "health.reading" : "health.never")} next={m?.quick_enabled === false ? null : next(m?.next_quick)} bad={m?.last_quick_success === false} />
          : <span aria-hidden className="text-faint">–</span>}
        {isKopia
          ? <Cell last={(failed && full && t("health.failed", { when: full })) || (full ?? t(waiting ? "health.reading" : m && !m.full_enabled ? "health.off" : "health.never"))} next={m && !m.full_enabled ? full && t("health.isOff") : next(m?.next_full)} bad={failed} />
          : <span aria-hidden className="text-faint">–</span>}
        {/* Folders that are known come from an index, whose time is on its way then. */}
        <Cell last={indexed === null ? t(place.isNew ? "health.notYet" : waiting || place.sources ? "health.reading" : "health.never") : format.ago(Math.min(indexed, now) / 1000, now)} />
      </TabLink>
    </li>
  );
}

/** When maintenance last ran in each repository, when it is next, and how old each index is. */
export function Health({ places, now }: CardProps) {
  const { t } = useTranslation("overview");
  const label = useRepoLabel();
  const shown = places.filter((p) => p.kind !== "server");
  if (!shown.length) return <Note>{t("health.none")}</Note>;
  return (
    <div>
      <div aria-hidden className="kl-cols grid grid-cols-[minmax(3.5rem,1fr)_repeat(3,minmax(0,1.6fr))] gap-x-3 border-b border-bd px-1 pb-1 text-(length:--fs-xs) text-muted">
        <span />{(["quick", "full", "index"] as const).map((id) => <span key={id} className="self-end truncate phone:whitespace-normal" title={t(`health.${id}Tip`)}>{t(`health.${id}`)}</span>)}
      </div>
      <ul>{shown.map((p) => <Place key={p.id} place={p} label={label(p.id)} now={now} />)}</ul>
    </div>
  );
}
