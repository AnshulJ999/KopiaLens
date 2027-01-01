import type { CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { openTab } from "@/address/view";
import * as format from "@/format/format";
import { Button } from "@/ui/Button";
import { cn } from "@/ui/cn";
import { Note } from "@/ui/parts";
import { openTool } from "@/screens/tools/data";
import type { DriveFacts, Drives as Facts } from "../facts/drives";
import type { CardProps } from "./cards";

/** Excluded shows a drive for every repository alike, so it opens in whichever is open. */
export const openDrive = (home: string, { path, computer, id }: DriveFacts): void => openTab(home, "excluded", { folder: path, ...(computer !== null && { drive: id }) });

/** What to say while there are no figures. `null`: there are some. */
export function NoDrives({ of, home }: { of: Facts; home: string | null }) {
  const { t } = useTranslation("overview");
  if (of.is === "unset") {
    return (
      <div className="flex flex-wrap items-center gap-3 py-1 text-xs">
        <p className="min-w-48 flex-1 text-muted">{t("driveList.unset")}</p>
        {home !== null && <Button onClick={() => openTab(home, "excluded", { page: "setup" })}>{t("driveList.setUp")}</Button>}
      </div>
    );
  }
  if (of.is === "unavailable") return <Note className="py-1">{t("driveList.unavailable")}</Note>;
  return of.drives.length ? null : <Note className="kl-late py-1">{t("driveList.reading")}</Note>;
}

const LOOK = { kopia: "bg-ok-solid", backblaze: "bg-backblaze", nowhere: "bg-faint", repository: "bg-bd" } as const;
const PARTS = ["kopia", "backblaze", "nowhere", "repository"] as const;

function Row({ of, home, hasBackblaze, hasMissing, isAlone }: { of: DriveFacts; home: string; hasBackblaze: boolean; hasMissing: boolean; isAlone: boolean }) {
  const { t } = useTranslation(["overview", "excluded", "files"]);
  const { size, free, missing, fresh, changed } = of;
  const all = size ?? PARTS.reduce((sum, part) => sum + of[part][1], 0);
  const waits = fresh[1] + changed[1];
  const figure = (part: "kopia" | "backblaze" | "nowhere") => (
    <span className="tabular-nums @3xl:text-right"><span className="text-muted @3xl:hidden">{t(isAlone && part === "backblaze" ? "overview:driveList.inBackblaze" : `overview:driveList.${part}`)} </span>{of[part][0] ? format.size(of[part][1]) : "–"}</span>
  );
  return (
    <li className="border-b border-bd-soft last:border-b-0">
      <button type="button" data-testid={`drive-${of.name}`} onClick={() => openDrive(home, of)}
        className="tap flex w-full flex-wrap items-center gap-x-3 gap-y-1 px-1 py-1.5 text-left text-xs hover:bg-hover @3xl:grid @3xl:grid-cols-(--columns)">
        <span className="truncate" translate="no"><b className="text-sm font-medium">{of.name}</b>{of.computer !== null && <span className="text-muted"> {t("excluded:on", { computer: of.computer })}</span>}</span>
        <span aria-hidden className="flex h-2 min-w-24 flex-1 gap-px overflow-hidden rounded-full bg-bd-soft/60 phone:order-last phone:basis-full">
          {PARTS.map((part) => of[part][1] > 0 && <span key={part} className={LOOK[part]} style={{ width: `${of[part][1] / all * 100}%` }} />)}
        </span>
        {!isAlone && figure("kopia")}
        {hasBackblaze && figure("backblaze")}
        {figure("nowhere")}
        {!isAlone && <span className={cn("tabular-nums @3xl:text-right", !waits && "phone:hidden")}><span className="text-muted @3xl:hidden">{t("overview:driveList.waits")} </span>{waits ? format.size(waits) : "–"}</span>}
        {hasMissing && <span className={cn("tabular-nums @3xl:text-right", missing[0] ? "font-medium text-danger" : "phone:hidden")}><span className="@3xl:hidden">{t("overview:driveList.missing")} </span>{missing[0] ? (missing[1] ? format.size(missing[1]) : t("files:count", { count: missing[0], shown: format.count(missing[0]) })) : "–"}</span>}
        <span className="text-muted tabular-nums @3xl:text-right">{free !== null && t("overview:disk.free", { size: format.size(free) })}</span>
      </button>
    </li>
  );
}

/** Each drive, and how much of what is on it has a backup. */
export function Drives({ drives: of, home, isAlone }: CardProps) {
  const { t } = useTranslation("overview");
  if (!of.drives.length || home === null) return <NoDrives of={of} home={home} />;
  const parts = PARTS.filter((p) => of.drives.some((d) => d[p][0] > 0));
  const hasMissing = of.drives.some((d) => d.missing[0] > 0);
  const columns = `${of.drives.some((d) => d.computer !== null) ? "9rem" : "3rem"} minmax(6rem, 1fr) repeat(${(isAlone ? 1 : 3) + Number(of.hasBackblaze) + Number(hasMissing)}, 6.25rem) 7rem`;
  const named = (id: "backblaze" | "nowhere", what: "" | "Key" | "Tip") => (id === "backblaze" ? `driveList.inBackblaze${what}` as const : `driveList.${id}Alone${what}` as const);
  const words = (p: (typeof PARTS)[number] | "waits" | "missing", what: "" | "Tip") => t(isAlone && (p === "backblaze" || (p === "nowhere" && what)) ? named(p, what) as "driveList.inBackblaze" : `driveList.${p}${what}` as "driveList.kopia");
  return (
    <div className="@container" style={{ "--columns": columns } as CSSProperties}>
      <div className="flex flex-wrap items-end gap-x-3 gap-y-1 border-b border-bd px-1 pb-1 text-(length:--fs-xs) text-muted @3xl:grid @3xl:grid-cols-(--columns)">
        <span className="hidden @3xl:block" />
        <span className="flex flex-wrap gap-x-3.5">{parts.map((p) => <span key={p} title={words(p, "Tip")} className="flex items-center gap-1.5"><span className={cn("size-2 rounded-[2px] outline outline-surface", LOOK[p])} />{t(isAlone && p === "backblaze" ? "driveList.inBackblazeKey" : `driveList.${p}Key`)}</span>)}</span>
        {([...(isAlone ? [] : ["kopia"] as const), ...(of.hasBackblaze ? ["backblaze"] as const : []), "nowhere", ...(isAlone ? [] : ["waits"] as const), ...(hasMissing ? ["missing"] as const : [])] as const).map((id) => <span key={id} title={words(id, "Tip")} className="hidden text-right @3xl:block">{words(id, "")}</span>)}
      </div>
      <ul>{of.drives.map((d) => <Row key={d.id} of={d} home={home} hasBackblaze={of.hasBackblaze} hasMissing={hasMissing} isAlone={isAlone} />)}</ul>
      {of.isPartial && <Note className="pt-1.5">{t("driveList.more")}</Note>}
      <button type="button" data-testid="drives-recovery" className="tap mt-1.5 px-1 text-xs text-muted underline underline-offset-2 hover:text-fg" onClick={() => openTool(home, "recovery")}>{t("driveList.recovery")}</button>
    </div>
  );
}
