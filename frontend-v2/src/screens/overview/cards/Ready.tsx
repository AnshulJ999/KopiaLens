import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import type { Covered } from "@/data/recovery";
import { useRepoLabel } from "@/data/repoNames";
import * as format from "@/format/format";
import { showMaintenance } from "@/panels/maintenance/Maintenance";
import { openSettings } from "@/panels/settings/openSettings";
import { showVerify } from "@/panels/verify/Verify";
import { cn } from "@/ui/cn";
import { Note } from "@/ui/parts";
import { type BackupPlace, ms } from "../facts/places";
import type { CardProps } from "./cards";

const GRID = "grid grid-cols-[minmax(3.5rem,1fr)_repeat(3,minmax(0,1.6fr))] items-baseline gap-x-3 px-1";

function Cell({ tone, tip, open, children }: { tone?: "warn" | "danger" | undefined; tip: string; open: () => void; children: ReactNode }) {
  return <button type="button" title={tip} onClick={open} className={cn("tap min-w-0 truncate text-left underline-offset-2 hover:underline", tone === "warn" && "text-warn", tone === "danger" && "text-danger")}>{children}</button>;
}

function Place({ place, label, covered, now }: { place: BackupPlace; label: string; covered: Covered | undefined; now: number }) {
  const { t } = useTranslation("overview");
  const { check, maintenance, isLoading } = place;
  const ago = (at: number | null) => (at === null ? null : format.ago(Math.min(at, now) / 1000, now));
  const checked = ago(ms(check?.at));
  const full = ago(ms(maintenance?.last_full));
  const none = t(isLoading || check === undefined ? "health.reading" : "health.never");
  const state = covered?.state;
  return (
    <li data-testid={`ready-${place.id}`} className={cn(GRID, "border-b border-bd-soft py-1.5 text-xs last:border-b-0")}>
      <span className="truncate font-medium" title={place.name} translate="no">{label}</span>
      <Cell tone={check?.is_good === false ? "danger" : check === null ? "warn" : undefined} open={() => showVerify(place.id)}
        tip={checked && check ? [format.moment(check.at), check.percent ? t("ready.read", { percent: format.count(check.percent) }) : t("ready.readNone")].join(" · ") : t("ready.neverTip")}>
        {checked ? check?.is_good ? checked : t("health.failed", { when: checked }) : none}
      </Cell>
      <Cell tone={place.needsMaintenance ? "warn" : undefined} tip={t("health.fullTip")} open={() => showMaintenance(place.id)}>{full ?? t(maintenance ? "health.never" : "health.reading")}</Cell>
      <Cell tone={state === "covered" || state === "impossible" || !state ? undefined : "warn"} tip={t("ready.keyTip")} open={() => openSettings("recovery")}>
        {state ? t(`ready.key.${state}`) : t("health.reading")}
      </Cell>
    </li>
  );
}

/** Whether a restore would work: when each repository was last checked and cleaned up, and whether there is a second way in. */
export function Ready({ places, recovery, now }: CardProps) {
  const { t } = useTranslation("overview");
  const label = useRepoLabel();
  const shown = places.filter((p) => p.kind === "kopia" && !p.demo && !p.isNew);
  if (!shown.length) return <Note>{t("ready.none")}</Note>;
  return (
    <div>
      <div aria-hidden className={cn(GRID, "kl-cols border-b border-bd pb-1 text-(length:--fs-xs) text-muted")}>
        <span />{(["check", "full", "recovery"] as const).map((id) => <span key={id} className="truncate phone:whitespace-normal">{t(`ready.${id}`)}</span>)}
      </div>
      <ul>{shown.map((p) => <Place key={p.id} place={p} label={label(p.id)} covered={recovery?.repos.find((r) => r.repo === p.id)} now={now} />)}</ul>
    </div>
  );
}
